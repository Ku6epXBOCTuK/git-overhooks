use crate::syntax::Language;

use super::config::Directives;
use super::doc::{self, DocPolicy, Marker};
use super::strings::StringStyle;

pub struct Syntax {
    pub language: Language,
    pub line: &'static [&'static str],
    pub block: bool,
    pub html: bool,
    pub doc: DocPolicy,
    pub strings: StringStyle,
}

const SLASH: &[&str] = &["//"];
const HASH: &[&str] = &["#"];
const DASH: &[&str] = &["--"];

const BLOCK_OPEN: &str = "/*";
const BLOCK_CLOSE: &str = "*/";
const HTML_OPEN: &str = "<!--";
const HTML_CLOSE: &str = "-->";

pub fn syntax_for(language: Language) -> Syntax {
    let (line, block, html, doc, strings): (
        &'static [&'static str],
        bool,
        bool,
        DocPolicy,
        StringStyle,
    ) = match language {
        Language::Rust => (
            SLASH,
            true,
            false,
            DocPolicy::rustdoc(false),
            StringStyle::Raw,
        ),
        Language::JsTs => (
            SLASH,
            true,
            false,
            DocPolicy::jsdoc(false),
            StringStyle::Backtick,
        ),
        Language::ComponentScript => (
            SLASH,
            true,
            true,
            DocPolicy::jsdoc(false),
            StringStyle::Backtick,
        ),
        Language::Markup => (SLASH, true, true, DocPolicy::none(), StringStyle::Plain),
        Language::Css | Language::CFamily => {
            (SLASH, true, false, DocPolicy::none(), StringStyle::Plain)
        }
        Language::Go => (SLASH, true, false, DocPolicy::none(), StringStyle::Backtick),
        Language::Php => (SLASH, true, false, DocPolicy::none(), StringStyle::Heredoc),
        Language::Python | Language::Toml => {
            (HASH, false, false, DocPolicy::none(), StringStyle::Triple)
        }
        Language::Shell | Language::Ruby => {
            (HASH, false, false, DocPolicy::none(), StringStyle::Heredoc)
        }
        Language::Yaml => (
            HASH,
            false,
            false,
            DocPolicy::none(),
            StringStyle::YamlBlock,
        ),
        Language::HashPlain => (HASH, false, false, DocPolicy::none(), StringStyle::Plain),
        Language::Lua => (DASH, false, false, DocPolicy::none(), StringStyle::LuaLong),
        Language::DashPlain => (DASH, false, false, DocPolicy::none(), StringStyle::Plain),
    };

    Syntax {
        language,
        line,
        block,
        html,
        doc,
        strings,
    }
}

pub fn extension_groups() -> Vec<(&'static str, Vec<&'static str>)> {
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
pub enum CommentKind {
    Note,
    RustDoc,
}

#[derive(Debug, Clone)]
pub struct CommentBlock {
    pub kind: CommentKind,
    pub start: usize,
    pub end: usize,
    pub marker: String,
    pub indent: String,
    pub pre: String,
    pub close: Option<String>,
    pub contents: Vec<String>,
}

impl CommentBlock {
    pub fn render(&self) -> Vec<String> {
        if let Some(close) = &self.close {
            let last = self.contents.len().saturating_sub(1);
            return self
                .contents
                .iter()
                .enumerate()
                .map(|(index, content)| {
                    let mut line = String::from(&self.indent);
                    if index == 0 {
                        line.push_str(&self.marker);
                    }
                    line.push_str(content);
                    if index == last {
                        line.push_str(close);
                    }
                    line
                })
                .collect();
        }

        self.contents
            .iter()
            .enumerate()
            .map(|(index, content)| {
                if index == 0 {
                    if self.pre.is_empty() {
                        format!("{}{}{}", self.indent, self.marker, content)
                    } else {
                        format!("{}{}{}", self.indent, self.pre, content)
                    }
                } else {
                    format!("{}{}{}", self.indent, self.marker, content)
                }
            })
            .collect()
    }
}

fn find_marker<'a>(trimmed: &'a str, markers: &[&'a str]) -> Option<&'a str> {
    markers
        .iter()
        .filter(|m| trimmed.starts_with(**m))
        .max_by_key(|m| m.len())
        .copied()
}

/// NOTE: detects a marker placed after code on the same line; quoted text is
/// treated as code so string literals containing "//" are never rewritten.
fn find_trailing_marker<'a>(trimmed: &'a str, markers: &[&'a str]) -> Option<(&'a str, usize)> {
    let mut best: Option<(&str, usize)> = None;

    for marker in markers {
        let mut from = 0;
        while let Some(index) = trimmed[from..].find(marker) {
            let start = from + index;
            from = start + marker.len();

            if start == 0 || !trimmed[..start].ends_with([' ', '\t']) {
                continue;
            }
            if trimmed[..start].trim().is_empty() {
                continue;
            }

            let rest = &trimmed[start + marker.len()..];
            let looks_like_text = !rest.contains(['"', '\'', '`'])
                && rest
                    .trim_start()
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic());
            if !looks_like_text {
                continue;
            }

            if best.is_none_or(|(_, best_start)| start < best_start) {
                best = Some((marker, start));
            }
            break;
        }
    }

    best
}

fn is_doc_comment(trimmed: &str) -> bool {
    trimmed.starts_with("///")
        || trimmed.starts_with("//!")
        || trimmed.starts_with("/*!")
        || trimmed.starts_with("*/")
        || trimmed == "*"
        || trimmed.starts_with("* ")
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

fn clean_content(raw: &str) -> String {
    raw.trim_end_matches(['\r']).trim_end().to_string()
}

fn parse_rust_line_doc(lines: &[&str], start: usize, marker: &str, skip: &[bool]) -> CommentBlock {
    let first = lines[start];
    let trimmed = first.trim_start_matches('\u{feff}').trim_start();
    let leading_offset = first.len() - trimmed.len();
    let indent = first[..leading_offset].to_string();
    let mut contents = vec![clean_content(&trimmed[marker.len()..])];
    let mut end = start;

    while end + 1 < lines.len() && !skip[end + 1] {
        let next = lines[end + 1].trim_start();
        if !next.starts_with(marker) {
            break;
        }
        contents.push(clean_content(&next[marker.len()..]));
        end += 1;
    }

    CommentBlock {
        kind: CommentKind::Note,
        start,
        end,
        marker: marker.to_string(),
        indent,
        pre: String::new(),
        close: None,
        contents,
    }
}

/// NOTE: unterminated block comments are skipped entirely, rewriting a partial
/// comment would risk eating real code.
fn parse_block_comment(
    lines: &[&str],
    start: usize,
    marker: &str,
    close_token: &str,
) -> Option<CommentBlock> {
    let first = lines[start];
    let bom_len = first.len() - first.trim_start_matches('\u{feff}').len();
    let indent_len = bom_len + (first[bom_len..].len() - first[bom_len..].trim_start().len());
    let indent = first[..indent_len].to_string();
    let body = &first[indent_len + marker.len()..];

    let mut contents = Vec::new();

    if let Some(index) = body.find(close_token) {
        contents.push(body[..index].to_string());
        let end = start;
        let close = body[index..].trim_end_matches(['\r']).to_string();
        return Some(CommentBlock {
            kind: CommentKind::Note,
            start,
            end,
            marker: marker.to_string(),
            indent,
            pre: String::new(),
            close: Some(close),
            contents,
        });
    }

    contents.push(clean_content(body));
    let mut index = start;
    loop {
        index += 1;
        if index >= lines.len() {
            return None;
        }
        let line = lines[index];
        match line.find(close_token) {
            Some(position) => {
                contents.push(clean_content(&line[..position]));
                let end = index;
                let prefix = &line[..position];
                let start = prefix
                    .char_indices()
                    .map(|(at, _)| at)
                    .find(|&at| at >= indent_len)
                    .unwrap_or(prefix.len());
                let close = format!("{}{}", &prefix[start..], close_token);
                return Some(CommentBlock {
                    kind: CommentKind::Note,
                    start,
                    end,
                    marker: marker.to_string(),
                    indent,
                    pre: String::new(),
                    close: Some(close),
                    contents,
                });
            }
            None => contents.push(clean_content(line)),
        }
    }
}

#[cfg(test)]
pub fn parse(source: &str, syntax: &Syntax) -> Vec<CommentBlock> {
    parse_with_doc(source, syntax, false, &Directives::default())
}

pub fn parse_with_doc(
    source: &str,
    syntax: &Syntax,
    plain_doc: bool,
    directives: &Directives,
) -> Vec<CommentBlock> {
    let policy = match syntax.doc {
        DocPolicy::JsDoc { .. } => DocPolicy::jsdoc(plain_doc),
        DocPolicy::RustDoc { .. } => DocPolicy::rustdoc(plain_doc),
        DocPolicy::None => DocPolicy::none(),
    };
    let lines: Vec<&str> = source.lines().collect();
    let skip = super::strings::skip_lines(source, syntax);
    let mut blocks = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        let trimmed = lines[index].trim_start_matches('\u{feff}').trim_start();

        if skip[index] {
            index += 1;
            continue;
        }

        if index == 0 && trimmed.starts_with("#!") {
            index += 1;
            continue;
        }

        if trimmed.starts_with(HTML_OPEN) && syntax.html {
            if let Some(block) = parse_block_comment(&lines, index, HTML_OPEN, HTML_CLOSE) {
                index = block.end + 1;
                if !is_block_directive(&block.contents[0], directives) {
                    blocks.push(block);
                }
                continue;
            }
            index += 1;
            continue;
        }

        if trimmed.starts_with(BLOCK_OPEN) && syntax.block {
            if trimmed.starts_with("/**") || trimmed.starts_with("/*!") {
                match parse_block_comment(&lines, index, BLOCK_OPEN, BLOCK_CLOSE) {
                    Some(block)
                        if doc::is_documentation(
                            &block.contents,
                            next_rust_line(&lines, block.end + 1),
                            if trimmed.starts_with("/**") {
                                Marker::Plain
                            } else {
                                Marker::Bang
                            },
                            policy,
                        ) =>
                    {
                        if matches!(policy, DocPolicy::RustDoc { .. }) {
                            blocks.push(CommentBlock {
                                kind: CommentKind::RustDoc,
                                ..block
                            });
                        }
                        index = block.end + 1;
                    }
                    Some(block) => {
                        index = block.end + 1;
                        if !is_block_directive(&block.contents[0], directives) {
                            blocks.push(block);
                        }
                    }
                    None => index = skip_block(&lines, index),
                }
                continue;
            }
            match parse_block_comment(&lines, index, BLOCK_OPEN, BLOCK_CLOSE) {
                Some(block) => {
                    index = block.end + 1;
                    if !is_block_directive(&block.contents[0], directives) {
                        blocks.push(block);
                    }
                }
                None => index = skip_block(&lines, index),
            }
            continue;
        }

        if matches!(policy, DocPolicy::RustDoc { .. })
            && (trimmed.starts_with("///") || trimmed.starts_with("//!"))
        {
            let marker = if trimmed.starts_with("///") {
                "///"
            } else {
                "//!"
            };
            let mut block = parse_rust_line_doc(&lines, index, marker, &skip);
            let next = next_rust_line(&lines, block.end + 1);
            let is_doc = doc::is_documentation(
                &block.contents,
                next,
                if marker == "///" {
                    Marker::Plain
                } else {
                    Marker::Bang
                },
                policy,
            );
            if is_doc {
                block.kind = CommentKind::RustDoc;
            }
            index = block.end + 1;
            blocks.push(block);
            continue;
        }

        if !matches!(policy, DocPolicy::RustDoc { .. }) && is_doc_comment(trimmed) {
            index += 1;
            continue;
        }

        let leading = find_marker(trimmed, syntax.line);
        let leading_offset = lines[index].len() - trimmed.len();

        let (marker, marker_start, indent, pre) = if let Some(marker) = leading {
            (
                marker,
                leading_offset,
                lines[index][..leading_offset].to_string(),
                String::new(),
            )
        } else {
            let Some((marker, start)) = find_trailing_marker(trimmed, syntax.line) else {
                index += 1;
                continue;
            };
            let absolute = leading_offset + start;
            (
                marker,
                absolute,
                lines[index][..absolute].to_string(),
                lines[index][absolute..absolute + marker.len()].to_string(),
            )
        };

        let rest = &lines[index][marker_start + marker.len()..];
        if is_directive(rest, directives) {
            index += 1;
            continue;
        }

        let mut contents = vec![clean_content(rest)];
        let mut end = index;
        while pre.is_empty() && end + 1 < lines.len() {
            if skip[end + 1] {
                break;
            }
            let next = lines[end + 1].trim_start();
            let Some(next_marker) = find_marker(next, syntax.line) else {
                break;
            };
            let next_rest = &next[next_marker.len()..];
            if is_directive(next_rest, directives) {
                break;
            }
            end += 1;
            contents.push(clean_content(next_rest));
        }

        blocks.push(CommentBlock {
            kind: CommentKind::Note,
            start: index,
            end,
            marker: marker.to_string(),
            indent,
            pre,
            close: None,
            contents,
        });

        index = end + 1;
    }

    blocks
}

fn skip_block(lines: &[&str], start: usize) -> usize {
    let mut index = start;
    while index < lines.len() {
        if lines[index].contains(BLOCK_CLOSE) {
            return index + 1;
        }
        index += 1;
    }
    lines.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slash() -> Syntax {
        Syntax {
            language: Language::JsTs,
            line: SLASH,
            block: true,
            html: false,
            doc: DocPolicy::none(),
            strings: StringStyle::default(),
        }
    }

    fn hash() -> Syntax {
        Syntax {
            language: Language::Python,
            line: HASH,
            block: false,
            html: false,
            doc: DocPolicy::none(),
            strings: StringStyle::default(),
        }
    }

    fn markup() -> Syntax {
        Syntax {
            language: Language::Markup,
            line: SLASH,
            block: true,
            html: true,
            doc: DocPolicy::none(),
            strings: StringStyle::default(),
        }
    }

    fn script() -> Syntax {
        Syntax {
            language: Language::JsTs,
            line: SLASH,
            block: true,
            html: false,
            doc: DocPolicy::jsdoc(false),
            strings: StringStyle::default(),
        }
    }

    fn rust() -> Syntax {
        syntax_for(Language::Rust)
    }

    #[test]
    fn groups_consecutive_lines() {
        let source = "// a\n// b\nlet x = 1;\n";
        let blocks = parse(source, &slash());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].contents, vec![" a", " b"]);
        assert_eq!(blocks[0].start, 0);
        assert_eq!(blocks[0].end, 1);
    }

    #[test]
    fn skips_doc_comments() {
        let source = "/// doc\n//! module\n// real\n";
        let blocks = parse(source, &slash());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].contents, vec![" real"]);
    }

    #[test]
    fn skips_directives() {
        let source = "// eslint-disable-next-line\n// prettier-ignore\n// go:generate x\n// nolint: all\n// real\n";
        let blocks = parse(source, &slash());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].contents, vec![" real"]);
    }

    #[test]
    fn skips_tool_directives_and_at_annotations_in_ts() {
        let source = "// @vitest-environment node\n// noqa: E501\n// node:coverage disable\n// swiftlint:disable all\n// real\nlet x = 1;\n";
        let blocks = parse(source, &script());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].contents, vec![" real"]);
    }

    #[test]
    fn directive_match_ignores_case() {
        let source = "// CHECKSTYLE:OFF\n// NOPMD\n// real\n";
        let blocks = parse(source, &slash());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].contents, vec![" real"]);
    }

    #[test]
    fn skips_configured_directives() {
        let source = "// team-lint: all\n// real\n";
        let mut directives = Directives::default();
        directives.extend(vec!["team-lint:".to_string()]);
        let blocks = parse_with_doc(source, &slash(), false, &directives);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].contents, vec![" real"]);
    }

    #[test]
    fn trailing_comment_keeps_code() {
        let source = "let x = 1; // NOTE: keep\n";
        let blocks = parse(source, &slash());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].render(), vec!["let x = 1; // NOTE: keep"]);
    }

    #[test]
    fn hash_syntax() {
        let source = "#!/usr/bin/env python\n# NOTE: run\n# code\n";
        let blocks = parse(source, &hash());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].contents, vec![" NOTE: run", " code"]);
    }

    #[test]
    fn byte_order_mark_is_ignored() {
        let source = "\u{feff}// NOTE: keep\nlet x = 1;\n";
        let blocks = parse(source, &slash());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].contents, vec![" NOTE: keep"]);
    }

    #[test]
    fn byte_order_mark_before_jsdoc() {
        let source = "\u{feff}/** to-do: fix */\nlet x = 1;\n";
        let blocks = parse(source, &script());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].contents, vec!["* to-do: fix "]);
    }

    #[test]
    fn every_extension_parses_its_comment_marker() {
        for (language, extension) in Language::extensions() {
            let syntax = syntax_for(language);
            let source = format!("{} NOTE: x\n", syntax.line[0]);
            let blocks = parse(&source, &syntax);
            assert_eq!(blocks.len(), 1, "{extension}");
            assert_eq!(blocks[0].contents, vec![" NOTE: x"], "{extension}");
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
            assert_eq!(blocks[0].contents, vec![" NOTE: outside"], "{extension}");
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
            assert_eq!(blocks[0].contents, vec![" NOTE: outside"], "{extension}");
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
        assert_eq!(blocks[0].contents, vec![" junk "]);
        assert_eq!(blocks[0].render(), vec!["/* junk */"]);
    }

    #[test]
    fn multiline_block_comment() {
        let source = "/*\n * one\n * two\n */\n.b {}\n";
        let blocks = parse(source, &slash());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].start, 0);
        assert_eq!(blocks[0].end, 3);
        assert_eq!(blocks[0].render().len(), 4);
        assert!(blocks[0].render().last().unwrap().ends_with("*/"));
    }

    #[test]
    fn multibyte_closing_line_keeps_close_token() {
        let source = "  /*\n ы*/";
        let blocks = parse(source, &slash());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].end, 1);
        assert_eq!(blocks[0].close.as_deref(), Some("*/"));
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
    fn prose_jsdoc_is_collected() {
        let source = "/**\n * Formats a date.\n */\nlet x = 1;\n";
        let blocks = parse(source, &script());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].render()[0], "/**");
        assert!(blocks[0].render().last().unwrap().ends_with("*/"));
    }

    #[test]
    fn jsdoc_wrapped_note_is_collected() {
        let source = "/** to-do: fix it */\nlet x = 1;\n";
        let blocks = parse(source, &script());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].contents, vec!["* to-do: fix it "]);
        assert_eq!(blocks[0].render(), vec!["/** to-do: fix it */"]);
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
        assert_eq!(blocks[0].render()[0], "<!-- old markup");
        assert_eq!(blocks[0].render().last().unwrap().trim_end(), "-->");
    }

    #[test]
    fn html_not_parsed_for_plain_script() {
        let source = "<!-- comment -->\nlet x = 1;\n";
        assert!(parse(source, &slash()).is_empty());
    }

    fn parse_with_plain_doc(source: &str) -> Vec<CommentBlock> {
        parse_with_doc(source, &script(), true, &Directives::default())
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
        assert_eq!(blocks[0].contents, vec!["* @description Text. "]);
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
        assert_eq!(blocks[0].start, 0);
        assert_eq!(blocks[0].end, 3);
    }

    #[test]
    fn rust_doc_without_signal_is_a_normal_comment() {
        let source = "/// note\nfn internal() {}\n";
        let blocks = parse(source, &rust());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].kind, CommentKind::Note);
        assert_eq!(blocks[0].contents, vec![" note"]);
    }

    #[test]
    fn rust_inner_doc_without_signal_is_a_normal_comment() {
        let source = "//! note\nfn main() {}\n";
        let blocks = parse(source, &rust());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].kind, CommentKind::Note);
        assert_eq!(blocks[0].contents, vec![" note"]);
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
