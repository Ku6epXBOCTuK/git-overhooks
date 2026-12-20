#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum StringStyle {
    #[default]
    Plain,
    Raw,
    Triple,
    Backtick,
    Heredoc,
    YamlBlock,
    LuaLong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) start: usize,
    pub(crate) end: usize,
}

impl Span {
    pub(crate) const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenKind {
    Line,
    Block,
}

#[derive(Debug, Clone)]
pub(crate) struct CommentToken {
    pub(crate) kind: TokenKind,
    pub(crate) span: Span,
    pub(crate) open: &'static str,
    pub(crate) close: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SourceLine {
    pub(crate) start: usize,
    pub(crate) text_end: usize,
    pub(crate) end: usize,
}

impl SourceLine {
    pub(crate) fn text<'a>(&self, source: &'a str) -> &'a str {
        &source[self.start..self.text_end]
    }
}

pub(crate) fn source_lines(source: &str) -> Vec<SourceLine> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'\n' {
            let mut text_end = index;

            if text_end > start && bytes[text_end - 1] == b'\r' {
                text_end -= 1;
            }

            lines.push(SourceLine {
                start,
                text_end,
                end: index + 1,
            });
            start = index + 1;
        }

        index += 1;
    }

    if start < bytes.len() {
        lines.push(SourceLine {
            start,
            text_end: bytes.len(),
            end: bytes.len(),
        });
    }

    lines
}

pub(crate) fn line_index(lines: &[SourceLine], offset: usize) -> usize {
    let index = lines.partition_point(|line| line.end <= offset);
    index.min(lines.len().saturating_sub(1))
}

mod scan;

pub(crate) use scan::tokenize;

#[cfg(test)]
mod tests;
