use super::config::Directives;
use super::doc::{self, DocPolicy, Marker, PlainDocs};
use super::lexer::{CommentToken, SourceLine, TokenKind, line_index, source_lines, tokenize};
use super::syntax::Syntax;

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
mod tests;
