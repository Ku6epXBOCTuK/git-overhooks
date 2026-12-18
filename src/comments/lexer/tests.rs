use super::*;
use crate::comments::doc::DocPolicy;
use crate::comments::syntax::{BlockDelimiters, Syntax};

fn syntax(style: StringStyle) -> Syntax {
    Syntax {
        language: crate::syntax::Language::JsTs,
        line: &["//"],
        blocks: &[BlockDelimiters::C],
        doc: DocPolicy::jsdoc(),
        strings: style,
    }
}

fn hash_syntax(style: StringStyle) -> Syntax {
    Syntax {
        language: crate::syntax::Language::Yaml,
        line: &["#"],
        blocks: &[],
        doc: DocPolicy::none(),
        strings: style,
    }
}

fn line_spans(source: &str, syntax: &Syntax) -> Vec<Span> {
    tokenize(source, syntax)
        .into_iter()
        .map(|token| token.span)
        .collect()
}

#[test]
fn code_lines_have_no_tokens() {
    let source = "let x = 1;\n// real comment\n";
    assert_eq!(tokenize(source, &syntax(StringStyle::default())).len(), 1);
    assert_eq!(
        line_spans(source, &syntax(StringStyle::default())),
        vec![Span::new(11, 26)]
    );
}

#[test]
fn raw_string_marks_inner_comment() {
    let source = "let a = r#\"\n    // text\n\"#;\n// real\n";
    let tokens = tokenize(source, &syntax(StringStyle::Raw));
    assert_eq!(tokens.len(), 1);
    assert_eq!(&source[tokens[0].span.start..tokens[0].span.end], "// real");
}

#[test]
fn raw_string_ends_after_the_closing_hashes() {
    let source = "let a = r#\"x\"#;\n// real comment\n";
    let tokens = tokenize(source, &syntax(StringStyle::Raw));
    assert_eq!(tokens.len(), 1);
    assert_eq!(
        &source[tokens[0].span.start..tokens[0].span.end],
        "// real comment"
    );
}

#[test]
fn unterminated_raw_string_runs_to_the_end_of_file() {
    let source = "let a = r#\"\n// text\n// more\n";
    assert!(tokenize(source, &syntax(StringStyle::Raw)).is_empty());
}

#[test]
fn triple_quoted_string_marks_inner_comment() {
    let source = "x = \"\"\"\n# not a comment\n\"\"\"\n";
    assert!(tokenize(source, &syntax(StringStyle::Triple)).is_empty());
}

#[test]
fn backtick_template_marks_inner_comment() {
    let source = "const s = `\n// text\n`;\n";
    assert!(tokenize(source, &syntax(StringStyle::Backtick)).is_empty());
}

#[test]
fn heredoc_marks_inner_comment() {
    let source = "cat <<EOF\n# text\nEOF\n# real\n";
    let tokens = tokenize(source, &hash_syntax(StringStyle::Heredoc));
    assert_eq!(tokens.len(), 1);
    assert_eq!(&source[tokens[0].span.start..tokens[0].span.end], "# real");
}

#[test]
fn yaml_block_scalar_marks_inner_comment() {
    let source = "key: |\n  # text\nnext: 1\n";
    let tokens = tokenize(source, &hash_syntax(StringStyle::YamlBlock));
    assert!(tokens.is_empty());
}

#[test]
fn single_line_string_does_not_skip_the_next_line() {
    let source = "let s = \"a // b\";\n// real comment\n";
    let tokens = tokenize(source, &syntax(StringStyle::default()));
    assert_eq!(tokens.len(), 1);
    assert_eq!(
        &source[tokens[0].span.start..tokens[0].span.end],
        "// real comment"
    );
}

#[test]
fn apostrophe_in_code_does_not_swallow_the_file() {
    let source = "let s = &'a str;\n// real comment\n";
    let tokens = tokenize(source, &syntax(StringStyle::default()));
    assert_eq!(tokens.len(), 1);
}

#[test]
fn comment_text_is_not_scanned_as_a_string() {
    let source = "// it's a comment\nlet x = 1;\n";
    let tokens = tokenize(source, &syntax(StringStyle::default()));
    assert_eq!(tokens.len(), 1);
}

#[test]
fn comment_after_closing_triple_quote_is_found() {
    let source = "x = \"\"\"\ntext\n\"\"\" // NOTE: tail\n";
    let tokens = tokenize(source, &syntax(StringStyle::Triple));
    assert_eq!(tokens.len(), 1);
    assert_eq!(
        &source[tokens[0].span.start..tokens[0].span.end],
        "// NOTE: tail"
    );
}

#[test]
fn comment_after_block_close_is_found() {
    let source = "/* open\nclose */ // NOTE: tail\n";
    let tokens = tokenize(source, &syntax(StringStyle::default()));
    assert_eq!(tokens.len(), 2);
    assert_eq!(
        &source[tokens[1].span.start..tokens[1].span.end],
        "// NOTE: tail"
    );
}

#[test]
fn comment_after_yaml_dedent_is_found() {
    let source = "key: |\n  text\nnext: 1 # NOTE: tail\n";
    let tokens = tokenize(source, &hash_syntax(StringStyle::YamlBlock));
    assert_eq!(tokens.len(), 1);
    assert_eq!(
        &source[tokens[0].span.start..tokens[0].span.end],
        "# NOTE: tail"
    );
}
