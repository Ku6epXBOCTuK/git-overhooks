use super::*;
use crate::comments::{
    config::Directives,
    doc::DocPolicy,
    lexer::StringStyle,
    parser,
    syntax::{self, BlockDelimiters, Syntax},
};

fn slash() -> Syntax {
    Syntax {
        language: Language::JsTs,
        line: &["//"],
        blocks: &[BlockDelimiters::C],
        doc: DocPolicy::none(),
        strings: StringStyle::default(),
    }
}

fn script() -> Syntax {
    Syntax {
        language: Language::JsTs,
        line: &["//"],
        blocks: &[BlockDelimiters::C],
        doc: DocPolicy::jsdoc(),
        strings: StringStyle::default(),
    }
}

fn blocks(source: &str) -> Vec<CommentBlock> {
    parser::parse(source, &slash())
}

fn apply_edits(source: &str, outcome: &Outcome) -> String {
    let mut out = source.to_string();
    let mut edits = outcome.edits.clone();
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.span.start));
    for edit in edits {
        out.replace_range(edit.span.start..edit.span.end, &edit.replacement);
    }
    out
}

fn outcome(source: &str) -> (Outcome, String) {
    let outcome = apply(
        &blocks(source).remove(0),
        &CommentConfig::default(),
        Language::JsTs,
    );
    let rendered = apply_edits(source, &outcome);
    (outcome, rendered)
}

fn rust_outcome(source: &str) -> Outcome {
    let syntax = syntax::syntax_for(crate::syntax::Language::Rust);
    let block = parser::parse_with_doc(
        source,
        &syntax,
        crate::comments::doc::PlainDocs::Forbidden,
        &Directives::default(),
    )
    .remove(0);
    assert_eq!(block.kind, CommentKind::RustDoc);
    apply(&block, &CommentConfig::default(), syntax.language)
}

#[test]
fn removes_comment_without_keyword() {
    let (outcome, _) = outcome("// just a comment\nlet x = 1;\n");
    assert!(outcome.actions.contains(&Action::NoKeyword));
}

#[test]
fn keeps_note() {
    let source = "// NOTE: keep\n";
    let (outcome, rendered) = outcome(source);
    assert_eq!(outcome.actions, Vec::new());
    assert_eq!(rendered, source);
}

#[test]
fn normalizes_variants() {
    let cases = [
        ("// to-do: x\n", "// TODO: x\n"),
        ("// TO-DO: x\n", "// TODO: x\n"),
        ("// fix-me: x\n", "// FIXME: x\n"),
        ("// FixMe: x\n", "// FIXME: x\n"),
    ];
    for (source, expected) in cases {
        let (outcome, rendered) = outcome(source);
        assert!(outcome.actions.contains(&Action::Normalized), "{source}");
        assert_eq!(rendered, expected);
    }
}

#[test]
fn truncates_to_three_lines_with_note() {
    let source = "// NOTE: one\n// two\n// three\n// four\n// five\n";
    let (outcome, rendered) = outcome(source);
    assert_eq!(
        outcome.actions,
        vec![Action::Truncated { lines: 5, max: 3 }]
    );
    assert_eq!(rendered, "// NOTE: [cut] one\n// two\n// three\n");
}

#[test]
fn normalizes_keyword_inside_block_comment() {
    let source = "/** to-do: fix it */\nlet x = 1;\n";
    let blocks = parser::parse(source, &script());
    let outcome = apply(&blocks[0], &CommentConfig::default(), Language::JsTs);
    assert!(outcome.actions.contains(&Action::Normalized));
    assert_eq!(
        apply_edits(source, &outcome),
        "/** TODO: fix it */\nlet x = 1;\n"
    );
}

#[test]
fn truncates_block_comment_without_losing_star() {
    let source = "/**\n * NOTE: one\n * two\n * three\n * four\n */\nlet x = 1;\n";
    let blocks = parser::parse(source, &script());
    let outcome = apply(&blocks[0], &CommentConfig::default(), Language::JsTs);
    assert!(
        outcome
            .actions
            .contains(&Action::Truncated { lines: 4, max: 3 })
    );
    assert_eq!(
        apply_edits(source, &outcome),
        "/**\n * NOTE: [cut] one\n * two\n * three */\nlet x = 1;\n"
    );
}

#[test]
fn detects_non_ascii() {
    let (outcome, _) = outcome("// NOTE: привет\n");
    assert!(outcome.actions.contains(&Action::NonAscii));
    assert_eq!(outcome.actions.len(), 1);
}

#[test]
fn reports_length_and_keyword_together() {
    let source = "// plain text\n// second\n// third\n// fourth\n";
    let (outcome, _) = outcome(source);
    assert!(outcome.actions.contains(&Action::NoKeyword));
    assert!(
        outcome
            .actions
            .contains(&Action::Truncated { lines: 4, max: 3 })
    );
}

#[test]
fn reports_non_ascii_and_length_together() {
    let source = "// NOTE: привет\n// second\n// third\n// fourth\n";
    let (outcome, _) = outcome(source);
    assert!(outcome.actions.contains(&Action::NonAscii));
    assert!(
        outcome
            .actions
            .contains(&Action::Truncated { lines: 4, max: 3 })
    );
}

#[test]
fn recognizes_decorated_keywords() {
    let cases = [
        ("// **NOTE**: x\n", "// NOTE: x\n"),
        ("// *NOTE*: x\n", "// NOTE: x\n"),
        ("// [NOTE]: x\n", "// NOTE: x\n"),
        ("// [TODO]: x\n", "// TODO: x\n"),
        ("// - TODO: x\n", "// TODO: x\n"),
        ("// 1. FIXME: x\n", "// FIXME: x\n"),
        ("// 2. to-do: x\n", "// TODO: x\n"),
    ];

    for (source, expected) in cases {
        let (outcome, rendered) = outcome(source);
        assert!(!outcome.actions.contains(&Action::NoKeyword), "{source}");
        assert!(outcome.actions.contains(&Action::Normalized), "{source}");
        assert_eq!(rendered, expected);
    }
}

#[test]
fn keeps_block_star_when_dropping_decorations() {
    let source = "/** **NOTE**: x */\nlet x = 1;\n";
    let blocks = parser::parse(source, &script());
    let outcome = apply(&blocks[0], &CommentConfig::default(), Language::JsTs);
    assert!(outcome.actions.contains(&Action::Normalized));
    assert_eq!(
        apply_edits(source, &outcome),
        "/** NOTE: x */\nlet x = 1;\n"
    );
}

#[test]
fn keyword_on_the_second_line_is_ignored() {
    let (outcome, _) = outcome("// plain text\n// NOTE: x\n");
    assert!(outcome.actions.contains(&Action::NoKeyword));
}

#[test]
fn decoration_only_line_is_skipped() {
    let source = "// **\n// NOTE: x\n";
    let (outcome, rendered) = outcome(source);
    assert_eq!(outcome.actions, Vec::new());
    assert_eq!(rendered, source);
}

#[test]
fn render_keeps_code_around_trailing_comment() {
    let source = "let x = 1; // NOTE: it\n";
    let (outcome, rendered) = outcome(source);
    assert_eq!(rendered, source);
    assert_eq!(outcome.edits, Vec::<TextEdit>::new());
}

#[test]
fn rust_doc_reports_only_ascii() {
    let outcome = rust_outcome("/// # Примеры\n/// text\npub fn f() {}\n");
    assert_eq!(outcome.actions, vec![Action::DocNonAscii]);
}

#[test]
fn rust_doc_ascii_has_no_actions() {
    let outcome = rust_outcome("/// # Examples\n/// text\npub fn f() {}\n");
    assert_eq!(outcome.actions, Vec::new());
    assert!(outcome.keyword.is_none());
}

#[test]
fn rust_doc_ignores_keyword_and_length() {
    let source = "/// # Examples\n/// note: one\n/// two\n/// three\n/// four\npub fn f() {}\n";
    let outcome = rust_outcome(source);
    assert_eq!(outcome.actions, Vec::new());
}
