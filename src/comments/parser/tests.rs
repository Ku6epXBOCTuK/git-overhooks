use super::*;
use crate::comments::lexer::StringStyle;
use crate::comments::syntax::{C_BLOCKS, C_HTML_BLOCKS, HASH, NO_BLOCKS, SLASH, syntax_for};
use crate::syntax::Language;

fn slash() -> Syntax {
    Syntax {
        language: Language::JsTs,
        line: SLASH,
        blocks: C_BLOCKS,
        doc: DocPolicy::none(),
        strings: StringStyle::default(),
    }
}

fn hash() -> Syntax {
    Syntax {
        language: Language::Python,
        line: HASH,
        blocks: NO_BLOCKS,
        doc: DocPolicy::none(),
        strings: StringStyle::default(),
    }
}

fn markup() -> Syntax {
    Syntax {
        language: Language::Markup,
        line: SLASH,
        blocks: C_HTML_BLOCKS,
        doc: DocPolicy::none(),
        strings: StringStyle::default(),
    }
}

fn script() -> Syntax {
    Syntax {
        language: Language::JsTs,
        line: SLASH,
        blocks: C_BLOCKS,
        doc: DocPolicy::jsdoc(),
        strings: StringStyle::default(),
    }
}

fn rust() -> Syntax {
    syntax_for(Language::Rust)
}

fn contents(block: &CommentBlock) -> Vec<String> {
    block.lines.iter().map(|line| line.text.clone()).collect()
}

#[test]
fn groups_consecutive_lines() {
    let source = "// a\n// b\nlet x = 1;\n";
    let blocks = parse(source, &slash());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec![" a", " b"]);
    assert_eq!(blocks[0].start_line, 0);
    assert_eq!(blocks[0].tokens.len(), 2);
}

#[test]
fn skips_doc_comments() {
    let source = "/// doc\n//! module\n// real\n";
    let blocks = parse(source, &slash());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec![" real"]);
}

#[test]
fn skips_directives() {
    let source = "// eslint-disable-next-line\n// prettier-ignore\n// go:generate x\n// nolint: all\n// real\n";
    let blocks = parse(source, &slash());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec![" real"]);
}

#[test]
fn skips_tool_directives_and_at_annotations_in_ts() {
    let source = "// @vitest-environment node\n// noqa: E501\n// node:coverage disable\n// swiftlint:disable all\n// real\nlet x = 1;\n";
    let blocks = parse(source, &script());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec![" real"]);
}

#[test]
fn directive_match_ignores_case() {
    let source = "// CHECKSTYLE:OFF\n// NOPMD\n// real\n";
    let blocks = parse(source, &slash());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec![" real"]);
}

#[test]
fn skips_configured_directives() {
    let source = "// team-lint: all\n// real\n";
    let mut directives = Directives::default();
    directives.extend(vec!["team-lint:".to_string()]);
    let blocks = parse_with_doc(source, &slash(), PlainDocs::Forbidden, &directives);
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec![" real"]);
}

#[test]
fn trailing_comment_keeps_code() {
    let source = "let x = 1; // NOTE: keep\n";
    let blocks = parse(source, &slash());
    assert_eq!(blocks.len(), 1);
    let token = &blocks[0].tokens[0];
    assert_eq!(&source[token.span.start..token.span.end], "// NOTE: keep");
    assert_eq!(blocks[0].lines[0].line_start, 0);
}

#[test]
fn hash_syntax() {
    let source = "#!/usr/bin/env python\n# NOTE: run\n# code\n";
    let blocks = parse(source, &hash());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec![" NOTE: run", " code"]);
}

#[test]
fn byte_order_mark_is_ignored() {
    let source = "\u{feff}// NOTE: keep\nlet x = 1;\n";
    let blocks = parse(source, &slash());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec![" NOTE: keep"]);
}

#[test]
fn byte_order_mark_before_jsdoc() {
    let source = "\u{feff}/** to-do: fix */\nlet x = 1;\n";
    let blocks = parse(source, &script());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec!["* to-do: fix "]);
}

#[test]
fn every_extension_parses_its_comment_marker() {
    for (language, extension) in Language::extensions() {
        let syntax = syntax_for(language);
        let source = format!("{} NOTE: x\n", syntax.line[0]);
        let blocks = parse(&source, &syntax);
        assert_eq!(blocks.len(), 1, "{extension}");
        assert_eq!(contents(&blocks[0]), vec![" NOTE: x"], "{extension}");
    }
}

#[test]
fn component_script_uses_backtick_strings() {
    for (language, extension) in Language::extensions() {
        if language != Language::ComponentScript {
            continue;
        }
        let syntax = syntax_for(language);
        let source = "const s = `\n// NOTE: inside\n`;\n// NOTE: outside\n";
        let blocks = parse(source, &syntax);
        assert_eq!(blocks.len(), 1, "{extension}");
        assert_eq!(contents(&blocks[0]), vec![" NOTE: outside"], "{extension}");
    }
}

#[test]
fn every_js_ts_extension_uses_js_ts_comments_and_strings() {
    for (language, extension) in Language::extensions() {
        if language != Language::JsTs {
            continue;
        }
        let syntax = syntax_for(language);
        let source = "const s = `\n// NOTE: inside\n`;\n// NOTE: outside\n";
        let blocks = parse(source, &syntax);
        assert_eq!(blocks.len(), 1, "{extension}");
        assert_eq!(contents(&blocks[0]), vec![" NOTE: outside"], "{extension}");
        assert!(
            parse("/** @param x */\nlet a = 1;\n", &syntax).is_empty(),
            "{extension}"
        );
    }
}

#[test]
fn inline_block_comment() {
    let source = "/* junk */\n.a {}\n";
    let blocks = parse(source, &slash());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec![" junk "]);
    let token = &blocks[0].tokens[0];
    assert_eq!(&source[token.span.start..token.span.end], "/* junk */");
}

#[test]
fn multiline_block_comment() {
    let source = "/*\n * one\n * two\n */\n.b {}\n";
    let blocks = parse(source, &slash());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].start_line, 0);
    assert_eq!(blocks[0].lines.len(), 4);
    let token = &blocks[0].tokens[0];
    assert!(source[token.span.start..token.span.end].ends_with("*/"));
}

#[test]
fn multibyte_closing_line_keeps_close_token() {
    let source = "  /*\n ы*/";
    let blocks = parse(source, &slash());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].lines.len(), 2);
    let close = blocks[0].close.as_ref().unwrap();
    let close_len = blocks[0].tokens[0].close.unwrap().len();
    assert_eq!(&source[close.start..close.start + close_len], "*/");
}

#[test]
fn jsdoc_with_tag_is_skipped() {
    let source = "/**\n * @param {string} a - x\n * @returns {void}\n */\nlet x = 1;\n";
    let blocks = parse(source, &script());
    assert!(blocks.is_empty());
}

#[test]
fn jsdoc_with_deprecated_is_skipped() {
    let source = "/** @deprecated use b */\nlet x = 1;\n";
    let blocks = parse(source, &script());
    assert!(blocks.is_empty());
}

#[test]
fn jsdoc_with_code_sample_is_skipped() {
    let source = "/**\n * Example:\n * ```js\n * a();\n * ```\n */\nlet x = 1;\n";
    let blocks = parse(source, &script());
    assert!(blocks.is_empty());
}

#[test]
fn jsdoc_with_link_is_skipped() {
    let source = "/** see {@link helper} for details */\nlet x = 1;\n";
    let blocks = parse(source, &script());
    assert!(blocks.is_empty());
}

#[test]
fn jsdoc_with_linkplain_is_skipped() {
    let source = "/** See {@linkplain Foo}. */\nexport function f() {}\n";
    let blocks = parse(source, &script());
    assert!(blocks.is_empty());
}

#[test]
fn prose_jsdoc_is_collected() {
    let source = "/**\n * Formats a date.\n */\nlet x = 1;\n";
    let blocks = parse(source, &script());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].start_line, 0);
    assert_eq!(blocks[0].lines.len(), 3);
}

#[test]
fn jsdoc_wrapped_note_is_collected() {
    let source = "/** to-do: fix it */\nlet x = 1;\n";
    let blocks = parse(source, &script());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec!["* to-do: fix it "]);
    let token = &blocks[0].tokens[0];
    assert_eq!(
        &source[token.span.start..token.span.end],
        "/** to-do: fix it */"
    );
}

#[test]
fn terse_block_is_treated_as_directive() {
    let source = "/*! terse */\nlet x = 1;\n";
    let blocks = parse(source, &script());
    assert!(blocks.is_empty());
}

#[test]
fn jsdoc_is_untouched_outside_script() {
    let source = "/** @param {string} a */\nlet x = 1;\n";
    let blocks = parse(source, &slash());
    assert_eq!(blocks.len(), 1);
}

#[test]
fn unterminated_block_is_skipped() {
    let source = "/* never closed\nlet x = 1;\n";
    let blocks = parse(source, &slash());
    assert!(blocks.is_empty());
}

#[test]
fn block_directive_is_skipped() {
    let source = "/* eslint-disable no-console */\nlet x = 1;\n";
    let blocks = parse(source, &slash());
    assert!(blocks.is_empty());
}

#[test]
fn html_comments() {
    let source = "<!-- old markup\n<p>x</p>\n-->\n<p>keep</p>\n";
    let blocks = parse(source, &markup());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].start_line, 0);
    assert_eq!(blocks[0].lines.len(), 3);
    let token = &blocks[0].tokens[0];
    assert!(source[token.span.start..token.span.end].ends_with("-->"));
}

#[test]
fn html_not_parsed_for_plain_script() {
    let source = "<!-- comment -->\nlet x = 1;\n";
    assert!(parse(source, &slash()).is_empty());
}

fn parse_with_plain_doc(source: &str) -> Vec<CommentBlock> {
    parse_with_doc(
        source,
        &script(),
        PlainDocs::Allowed,
        &Directives::default(),
    )
}

#[test]
fn plain_jsdoc_above_member_is_skipped_when_allowed() {
    let source = "interface Props {\n  /** Text on the button. */\n  label?: string;\n}\n";
    assert!(parse_with_plain_doc(source).is_empty());
}

#[test]
fn plain_jsdoc_above_export_is_skipped_when_allowed() {
    let source = "/** Default size. */\nexport const size = 16;\n";
    assert!(parse_with_plain_doc(source).is_empty());
}

#[test]
fn multiline_plain_jsdoc_above_declaration_is_skipped() {
    let source = "/**\n * Text on the button.\n */\nfunction Button() {}\n";
    assert!(parse_with_plain_doc(source).is_empty());
}

#[test]
fn detached_plain_jsdoc_is_collected() {
    let source = "/** Text on the button. */\n\nlabel?: string;\n";
    assert_eq!(parse_with_plain_doc(source).len(), 1);
}

#[test]
fn plain_jsdoc_above_statement_is_collected() {
    let source = "function render() {\n  /** Wrapped note. */\n  return value;\n}\n";
    assert_eq!(parse_with_plain_doc(source).len(), 1);
}

#[test]
fn plain_jsdoc_is_collected_outside_doc_paths() {
    let source = "interface Props {\n  /** Text. */\n  label?: string;\n}\n";
    assert_eq!(parse(source, &script()).len(), 1);
}

#[test]
fn description_tag_is_jsdoc() {
    let source = "/** @description Text. */\nlet x = 1;\n";
    assert!(parse(source, &script()).is_empty());
}

#[test]
fn detached_tagged_jsdoc_is_collected() {
    let source = "/** @description Text. */\n\nlet x = 1;\n";
    let blocks = parse(source, &script());
    assert_eq!(blocks.len(), 1);
    assert_eq!(contents(&blocks[0]), vec!["* @description Text. "]);
}

#[test]
fn detached_jsdoc_link_is_collected() {
    let source = "/** see {@link helper} */\n\nfunction run() {}\n";
    let blocks = parse(source, &script());
    assert_eq!(blocks.len(), 1);
}

#[test]
fn tagged_jsdoc_above_statement_is_collected() {
    let source = "function render() {\n  /** @returns Text. */\n  return value;\n}\n";
    let blocks = parse(source, &script());
    assert_eq!(blocks.len(), 1);
}

#[test]
fn rust_doc_with_signal_is_collected_as_documentation() {
    let source = "/// # Examples\n/// ```rust\n/// f();\n/// ```\npub fn f() {}\n";
    let blocks = parse(source, &rust());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, CommentKind::RustDoc);
    assert_eq!(blocks[0].start_line, 0);
    assert_eq!(blocks[0].lines.len(), 4);
}

#[test]
fn rust_doc_without_signal_is_a_normal_comment() {
    let source = "/// note\nfn internal() {}\n";
    let blocks = parse(source, &rust());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, CommentKind::Note);
    assert_eq!(contents(&blocks[0]), vec![" note"]);
}

#[test]
fn rust_inner_doc_without_signal_is_a_normal_comment() {
    let source = "//! note\nfn main() {}\n";
    let blocks = parse(source, &rust());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, CommentKind::Note);
    assert_eq!(contents(&blocks[0]), vec![" note"]);
}

#[test]
fn rust_block_doc_with_signal_is_documentation() {
    let source = "/**\n * # Examples\n * ```rust\n * f();\n * ```\n */\npub fn f() {}\n";
    let blocks = parse(source, &rust());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, CommentKind::RustDoc);
}

#[test]
fn rust_indented_doc_does_not_swallow_next_comment() {
    let source = "///     let x = 1;\npub fn f() {}\n// NOTE: keep\n";
    let blocks = parse(source, &rust());
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].kind, CommentKind::RustDoc);
    assert_eq!(blocks[1].kind, CommentKind::Note);
}

#[test]
fn rust_doc_above_private_item_is_a_note() {
    let source = "/// # Examples\n/// ```rust\n/// f();\n/// ```\nfn internal() {}\n";
    let blocks = parse(source, &rust());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, CommentKind::Note);
}

#[test]
fn rust_doc_inside_body_is_a_note() {
    let source = "fn outer() {\n    /// # Examples\n    /// ```rust\n    /// f();\n    /// ```\n    let x = 1;\n}\n";
    let blocks = parse(source, &rust());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, CommentKind::Note);
}

#[test]
fn detached_rust_doc_is_a_note() {
    let source = "/// # Examples\n/// text\n\npub fn f() {}\n";
    let blocks = parse(source, &rust());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, CommentKind::Note);
}

#[test]
fn rust_doc_above_public_item_with_attribute_is_documentation() {
    let source = "/// # Examples\n/// text\n#[inline]\npub fn f() {}\n";
    let blocks = parse(source, &rust());
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, CommentKind::RustDoc);
}

#[test]
fn triple_slash_still_skipped_outside_rust() {
    assert!(parse("/// <reference path=\"a.d.ts\" />\nlet x = 1;\n", &script()).is_empty());
}
