use crate::syntax::Language;

use super::config::Directives;
use super::doc::{self, DocPolicy, Marker, PlainDocs};
use super::lexer::{
    CommentToken, SourceLine, StringStyle, TokenKind, line_index, source_lines, tokenize,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BlockDelimiters {
    pub(crate) open: &'static str,
    pub(crate) close: &'static str,
}

impl BlockDelimiters {
    pub(crate) const C: Self = Self {
        open: "/*",
        close: "*/",
    };
    pub(crate) const HTML: Self = Self {
        open: "<!--",
        close: "-->",
    };
}

pub(crate) struct Syntax {
    pub(crate) language: Language,
    pub(crate) line: &'static [&'static str],
    pub(crate) blocks: &'static [BlockDelimiters],
    pub(crate) doc: DocPolicy,
    pub(crate) strings: StringStyle,
}

const SLASH: &[&str] = &["//"];
const HASH: &[&str] = &["#"];
const DASH: &[&str] = &["--"];
const NO_BLOCKS: &[BlockDelimiters] = &[];
const C_BLOCKS: &[BlockDelimiters] = &[BlockDelimiters::C];
const C_HTML_BLOCKS: &[BlockDelimiters] = &[BlockDelimiters::C, BlockDelimiters::HTML];

pub(crate) fn syntax_for(language: Language) -> Syntax {
    let (line, blocks, doc, strings): (
        &'static [&'static str],
        &'static [BlockDelimiters],
        DocPolicy,
        StringStyle,
    ) = match language {
        Language::Rust => (SLASH, C_BLOCKS, DocPolicy::rustdoc(), StringStyle::Raw),
        Language::JsTs => (SLASH, C_BLOCKS, DocPolicy::jsdoc(), StringStyle::Backtick),
        Language::ComponentScript => (
            SLASH,
            C_HTML_BLOCKS,
            DocPolicy::jsdoc(),
            StringStyle::Backtick,
        ),
        Language::Markup => (SLASH, C_HTML_BLOCKS, DocPolicy::none(), StringStyle::Plain),
        Language::Css | Language::CFamily => {
            (SLASH, C_BLOCKS, DocPolicy::none(), StringStyle::Plain)
        }
        Language::Go => (SLASH, C_BLOCKS, DocPolicy::none(), StringStyle::Backtick),
        Language::Php => (SLASH, C_BLOCKS, DocPolicy::none(), StringStyle::Heredoc),
        Language::Python | Language::Toml => {
            (HASH, NO_BLOCKS, DocPolicy::none(), StringStyle::Triple)
        }
        Language::Shell | Language::Ruby => {
            (HASH, NO_BLOCKS, DocPolicy::none(), StringStyle::Heredoc)
        }
        Language::Yaml => (HASH, NO_BLOCKS, DocPolicy::none(), StringStyle::YamlBlock),
        Language::HashPlain => (HASH, NO_BLOCKS, DocPolicy::none(), StringStyle::Plain),
        Language::Lua => (DASH, NO_BLOCKS, DocPolicy::none(), StringStyle::LuaLong),
        Language::DashPlain => (DASH, NO_BLOCKS, DocPolicy::none(), StringStyle::Plain),
    };

    Syntax {
        language,
        line,
        blocks,
        doc,
        strings,
    }
}

pub(crate) fn extension_groups() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut groups: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    for (language, extension) in Language::extensions() {
        let marker = syntax_for(language).line[0];
        match groups.iter_mut().find(|(existing, _)| *existing == marker) {
            Some((_, extensions)) => extensions.push(extension),
            None => groups.push((marker, vec![extension])),
        }
    }
    groups
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommentKind {
    Note,
    RustDoc,
}

#[derive(Debug, Clone)]
pub(crate) struct CommentLine {
    pub(crate) text: String,
    pub(crate) start: usize,
    pub(crate) line_start: usize,
    pub(crate) line_end: usize,
}

impl CommentLine {
    pub(crate) fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct BlockClose {
    pub(crate) start: usize,
    pub(crate) prefix: String,
}

#[derive(Debug, Clone)]
pub(crate) struct CommentBlock {
    pub(crate) kind: CommentKind,
    pub(crate) tokens: Vec<CommentToken>,
    pub(crate) lines: Vec<CommentLine>,
    pub(crate) close: Option<BlockClose>,
    pub(crate) start_line: usize,
}

impl CommentBlock {
    pub(crate) fn is_block(&self) -> bool {
        self.close.is_some()
    }
}

fn clean_content(raw: &str) -> String {
    raw.trim_end_matches('\r').trim_end().to_string()
}

fn is_leading(source: &str, line: &SourceLine, offset: usize) -> bool {
    source[line.start..offset]
        .chars()
        .all(|ch| ch.is_whitespace() || ch == '\u{feff}')
}

fn line_content(
    source: &str,
    lines: &[SourceLine],
    token: &CommentToken,
    marker_len: usize,
) -> CommentLine {
    let line_index_value = line_index(lines, token.span.start);
    let bounds = &lines[line_index_value];
    let content_start = token.span.start + marker_len;
    CommentLine {
        text: clean_content(&source[content_start..token.span.end]),
        start: content_start,
        line_start: bounds.start,
        line_end: bounds.end,
    }
}

fn block_content_lines(
    source: &str,
    lines: &[SourceLine],
    token: &CommentToken,
    close: &str,
) -> Vec<CommentLine> {
    let start_line = line_index(lines, token.span.start);
    let end_line = line_index(lines, token.span.end.saturating_sub(1));
    let body_start = token.span.start + token.open.len();
    let body_end = token.span.end - close.len();

    if start_line == end_line {
        let bounds = &lines[start_line];
        return vec![CommentLine {
            text: source[body_start..body_end].to_string(),
            start: body_start,
            line_start: bounds.start,
            line_end: bounds.end,
        }];
    }

    let mut out = Vec::new();
    for (line_number, bounds) in lines.iter().enumerate().take(end_line + 1).skip(start_line) {
        let segment_start = if line_number == start_line {
            body_start
        } else {
            bounds.start
        };
        let segment_end = if line_number == end_line {
            body_end
        } else {
            bounds.text_end
        };
        out.push(CommentLine {
            text: clean_content(&source[segment_start..segment_end]),
            start: segment_start,
            line_start: bounds.start,
            line_end: bounds.end,
        });
    }
    out
}

fn trailing_whitespace(text: &str) -> &str {
    let trimmed = text.trim_end_matches([' ', '\t']);
    &text[trimmed.len()..]
}

fn next_rust_line<'a>(lines: &[&'a str], mut index: usize) -> Option<&'a str> {
    let mut depth: usize = 0;
    while let Some(line) = lines.get(index) {
        let trimmed = line.trim_start();
        if depth == 0 && !trimmed.starts_with("#[") {
            return Some(line);
        }
        depth += trimmed.matches('[').count();
        depth = depth.saturating_sub(trimmed.matches(']').count());
        index += 1;
    }
    None
}

fn is_directive(content: &str, directives: &Directives) -> bool {
    directives.matches(content)
}

fn is_block_directive(content: &str, directives: &Directives) -> bool {
    directives.matches_block(content)
}

fn rust_doc_line(
    source: &str,
    lines: &[SourceLine],
    texts: &[&str],
    tokens: &[CommentToken],
    index: usize,
    policy: DocPolicy,
    blocks: &mut Vec<CommentBlock>,
) -> usize {
    let token = &tokens[index];
    let raw = &source[token.span.start..token.span.end];
    let marker = if raw.starts_with("///") { "///" } else { "//!" };
    let line_number = line_index(lines, token.span.start);
    let mut last = index;
    let mut end_line = line_number;
    while last + 1 < tokens.len() {
        let next = &tokens[last + 1];
        if next.kind != TokenKind::Line {
            break;
        }
        let next_line = line_index(lines, next.span.start);
        if next_line != end_line + 1 {
            break;
        }
        if !is_leading(source, &lines[next_line], next.span.start) {
            break;
        }
        let next_raw = &source[next.span.start..next.span.end];
        if !next_raw.starts_with(marker) {
            break;
        }
        last += 1;
        end_line = next_line;
    }

    let group = &tokens[index..=last];
    let block_lines: Vec<CommentLine> = group
        .iter()
        .map(|item| line_content(source, lines, item, marker.len()))
        .collect();
    let contents: Vec<String> = block_lines.iter().map(|line| line.text.clone()).collect();
    let doc_marker = if marker == "///" {
        Marker::Plain
    } else {
        Marker::Bang
    };
    let is_doc = doc::is_documentation(
        &contents,
        next_rust_line(texts, end_line + 1),
        doc_marker,
        policy,
    );
    blocks.push(CommentBlock {
        kind: if is_doc {
            CommentKind::RustDoc
        } else {
            CommentKind::Note
        },
        tokens: group.to_vec(),
        lines: block_lines,
        close: None,
        start_line: line_number,
    });
    last + 1
}

fn line_note(
    source: &str,
    lines: &[SourceLine],
    tokens: &[CommentToken],
    index: usize,
    policy: DocPolicy,
    directives: &Directives,
    blocks: &mut Vec<CommentBlock>,
) -> usize {
    let token = &tokens[index];
    let line_number = line_index(lines, token.span.start);
    let leading = is_leading(source, &lines[line_number], token.span.start);
    let raw = &source[token.span.start..token.span.end];

    if leading
        && !matches!(policy, DocPolicy::RustDoc { .. })
        && (raw.starts_with("///") || raw.starts_with("//!"))
    {
        return index + 1;
    }
    let marker_len = token.open.len();
    let first_line = line_content(source, lines, token, marker_len);
    if is_directive(&first_line.text, directives) {
        return index + 1;
    }

    let mut group_tokens = vec![token.clone()];
    let mut group_lines = vec![first_line];
    let mut last = index;
    let mut end_line = line_number;

    if leading {
        while last + 1 < tokens.len() {
            let next = &tokens[last + 1];
            if next.kind != TokenKind::Line {
                break;
            }
            let next_line_number = line_index(lines, next.span.start);
            if next_line_number != end_line + 1 {
                break;
            }
            if !is_leading(source, &lines[next_line_number], next.span.start) {
                break;
            }
            let next_line = line_content(source, lines, next, next.open.len());
            if is_directive(&next_line.text, directives) {
                break;
            }
            last += 1;
            end_line = next_line_number;
            group_tokens.push(next.clone());
            group_lines.push(next_line);
        }
    }

    blocks.push(CommentBlock {
        kind: CommentKind::Note,
        tokens: group_tokens,
        lines: group_lines,
        close: None,
        start_line: line_number,
    });
    last + 1
}

fn block_comment(
    source: &str,
    lines: &[SourceLine],
    texts: &[&str],
    token: &CommentToken,
    policy: DocPolicy,
    directives: &Directives,
) -> Option<CommentBlock> {
    let close = token.close?;
    let line_number = line_index(lines, token.span.start);
    let leading = is_leading(source, &lines[line_number], token.span.start);
    let block_lines = block_content_lines(source, lines, token, close);
    let contents: Vec<String> = block_lines.iter().map(|line| line.text.clone()).collect();
    let end_line = line_index(lines, token.span.end.saturating_sub(1));
    let close_start = token.span.end - close.len();
    let closing_bounds = &lines[end_line];
    let close_info = BlockClose {
        start: close_start,
        prefix: trailing_whitespace(&source[closing_bounds.start..close_start]).to_string(),
    };

    let raw = &source[token.span.start..];
    let doc_marker = if leading && token.open == "/*" {
        if raw.starts_with("/**") {
            Some(Marker::Plain)
        } else if raw.starts_with("/*!") {
            Some(Marker::Bang)
        } else {
            None
        }
    } else {
        None
    };

    if let Some(marker) = doc_marker {
        let is_doc = doc::is_documentation(
            &contents,
            next_rust_line(texts, end_line + 1),
            marker,
            policy,
        );
        if is_doc {
            if matches!(policy, DocPolicy::RustDoc { .. }) {
                return Some(CommentBlock {
                    kind: CommentKind::RustDoc,
                    tokens: vec![token.clone()],
                    lines: block_lines,
                    close: Some(close_info),
                    start_line: line_number,
                });
            }
            return None;
        }
    }

    if is_block_directive(&block_lines[0].text, directives) {
        return None;
    }
    Some(CommentBlock {
        kind: CommentKind::Note,
        tokens: vec![token.clone()],
        lines: block_lines,
        close: Some(close_info),
        start_line: line_number,
    })
}

pub(crate) fn parse_with_doc(
    source: &str,
    syntax: &Syntax,
    plain_doc: PlainDocs,
    directives: &Directives,
) -> Vec<CommentBlock> {
    let policy = syntax.doc.with_plain(plain_doc);
    let lines = source_lines(source);
    let texts: Vec<&str> = lines.iter().map(|line| line.text(source)).collect();
    let tokens = tokenize(source, syntax);
    let mut blocks = Vec::new();
    let mut index = 0;

    while index < tokens.len() {
        let token = &tokens[index];
        if token.kind == TokenKind::Line {
            let line_number = line_index(&lines, token.span.start);
            let leading = is_leading(source, &lines[line_number], token.span.start);
            let raw = &source[token.span.start..token.span.end];
            let rust_doc_marker = ["///", "//!"]
                .into_iter()
                .find(|marker| raw.starts_with(marker));

            if leading && matches!(policy, DocPolicy::RustDoc { .. }) && rust_doc_marker.is_some() {
                index = rust_doc_line(source, &lines, &texts, &tokens, index, policy, &mut blocks);
            } else {
                index = line_note(
                    source,
                    &lines,
                    &tokens,
                    index,
                    policy,
                    directives,
                    &mut blocks,
                );
            }
            continue;
        }

        if let Some(block) = block_comment(source, &lines, &texts, token, policy, directives) {
            blocks.push(block);
        }
        index += 1;
    }

    blocks
}

#[cfg(test)]
pub(crate) fn parse(source: &str, syntax: &Syntax) -> Vec<CommentBlock> {
    parse_with_doc(source, syntax, PlainDocs::Forbidden, &Directives::default())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
