use std::ops::Range;

use proc_macro2::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ByteSpan {
    pub start: usize,
    pub end: usize,
}

impl ByteSpan {
    pub(crate) fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

#[derive(Debug)]
pub(crate) struct LineRow {
    pub start: usize,
    pub content_end: usize,
    pub end: usize,
}

#[derive(Debug)]
pub(crate) struct LineIndex<'a> {
    source: &'a str,
    rows: Vec<LineRow>,
}

impl<'a> LineIndex<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        let bytes = source.as_bytes();
        let mut rows = Vec::new();
        let mut start = 0usize;

        while start < bytes.len() {
            let Some(offset) = bytes[start..].iter().position(|byte| *byte == b'\n') else {
                rows.push(LineRow {
                    start,
                    content_end: bytes.len(),
                    end: bytes.len(),
                });
                break;
            };
            let newline = start + offset;
            let content_end = if newline > start && bytes[newline - 1] == b'\r' {
                newline - 1
            } else {
                newline
            };
            rows.push(LineRow {
                start,
                content_end,
                end: newline + 1,
            });
            start = newline + 1;
        }

        if rows.is_empty() {
            rows.push(LineRow {
                start: 0,
                content_end: 0,
                end: 0,
            });
        }

        Self { source, rows }
    }

    pub(crate) fn line_of(&self, offset: usize) -> usize {
        let offset = offset.min(self.source.len());
        let index = self
            .rows
            .partition_point(|row| row.start <= offset)
            .saturating_sub(1);
        index.min(self.rows.len() - 1)
    }

    pub(crate) fn line_text(&self, line: usize) -> &'a str {
        let row = &self.rows[line];
        &self.source[row.start..row.content_end]
    }

    pub(crate) fn is_blank(&self, line: usize) -> bool {
        self.line_text(line).trim().is_empty()
    }

    pub(crate) fn raw_line(&self, line: usize) -> &'a str {
        let row = &self.rows[line];
        &self.source[row.start..row.end]
    }

    pub(crate) fn edit_range(&self, start_line: usize, end_line: usize) -> Range<usize> {
        self.rows[start_line].start..self.rows[end_line].start
    }

    fn line_column(&self, source: &str, line: usize, column: usize) -> usize {
        let Some(row) = self.rows.get(line.saturating_sub(1)) else {
            return source.len();
        };
        let slice = &source[row.start..row.content_end];
        slice
            .char_indices()
            .nth(column)
            .map_or(row.content_end, |(offset, _)| row.start + offset)
    }

    pub(crate) fn span_range(&self, span: Span) -> ByteSpan {
        let start = span.start();
        let end = span.end();
        let first = self.line_column(self.source, start.line, start.column);
        let last = self.line_column(self.source, end.line, end.column);
        ByteSpan::new(first.min(last), first.max(last))
    }

    pub(crate) fn oxc_span(&self, span: oxc_span::Span) -> ByteSpan {
        let start = (span.start as usize).min(self.source.len());
        let end = (span.end as usize).min(self.source.len());
        ByteSpan::new(start.min(end), start.max(end))
    }
}
