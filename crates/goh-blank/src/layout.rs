use std::ops::Range;

use crate::lines::LineIndex;
use crate::outline::{ItemKind, List, ListContext};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Spacing {
    Tight,
    Blank,
    Preserve,
}

impl Spacing {
    fn resolve(self, grouping: Grouping) -> Self {
        match self {
            Self::Preserve => match grouping {
                Grouping::Tight => Self::Tight,
                Grouping::Separated => Self::Blank,
            },
            other => other,
        }
    }

    fn blank_lines(self) -> usize {
        match self {
            Self::Tight | Self::Preserve => 0,
            Self::Blank => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grouping {
    Tight,
    Separated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommentNesting {
    Nested,
    Flat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GapKind {
    Between,
    AfterOpen,
    BeforeClose,
    EmptyContainer,
}

impl GapKind {
    fn after_open(self) -> bool {
        matches!(self, Self::AfterOpen | Self::EmptyContainer)
    }

    fn before_close(self) -> bool {
        matches!(self, Self::BeforeClose | Self::EmptyContainer)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Change {
    pub line: usize,
    pub expected: Spacing,
}

#[derive(Debug)]
pub(crate) struct Formatted {
    pub output: String,
    pub changes: Vec<Change>,
}

struct Edit {
    range: Range<usize>,
    replacement: String,
    change: Change,
}

fn spacing(context: ListContext, previous: ItemKind, next: ItemKind) -> Spacing {
    if matches!(context, ListContext::Impl | ListContext::Trait) {
        return Spacing::Blank;
    }

    match (previous, next) {
        (ItemKind::Import, ItemKind::Import)
        | (ItemKind::Module, ItemKind::Module)
        | (ItemKind::Constant, ItemKind::Constant)
        | (ItemKind::Declaration | ItemKind::Simple, ItemKind::Declaration | ItemKind::Simple) => {
            Spacing::Preserve
        }
        _ => Spacing::Blank,
    }
}

struct GapBlocks<'a> {
    lines: &'a LineIndex<'a>,
    blocks: Vec<(usize, usize)>,
    grouping: Grouping,
}

impl<'a> GapBlocks<'a> {
    fn new(
        lines: &'a LineIndex<'a>,
        start_line: usize,
        end_line: usize,
        protected: &[bool],
    ) -> Self {
        let mut blocks: Vec<(usize, usize)> = Vec::new();
        let mut current: Option<(usize, usize)> = None;
        let mut grouping = Grouping::Tight;

        for line in start_line..end_line {
            let is_protected = protected.get(line - start_line).copied().unwrap_or(false);

            if lines.is_blank(line) && !is_protected {
                grouping = Grouping::Separated;

                if let Some(block) = current.take() {
                    blocks.push(block);
                }
            } else if let Some((_, end)) = &mut current {
                *end = line;
            } else {
                current = Some((line, line));
            }
        }

        if let Some(block) = current {
            blocks.push(block);
        }

        Self {
            lines,
            blocks,
            grouping,
        }
    }

    fn attached_to_next(&self, next_line: usize) -> bool {
        self.blocks
            .last()
            .is_some_and(|(_, end)| *end + 1 == next_line)
    }

    fn render(
        &self,
        source: &str,
        range: Range<usize>,
        next_line: usize,
        base: Spacing,
        kind: GapKind,
        newline: &str,
    ) -> Option<(String, Spacing)> {
        let mut replacement = String::new();
        let base = base.resolve(self.grouping);
        let attached_last = self.attached_to_next(next_line);
        let after_open = kind.after_open();
        let before_close = kind.before_close();

        for (index, (start, end)) in self.blocks.iter().enumerate() {
            let attached = attached_last && index + 1 == self.blocks.len();
            let before = if index == 0 {
                if attached {
                    base.blank_lines()
                } else {
                    usize::from(!after_open)
                }
            } else {
                1
            };

            for _ in 0..before {
                replacement.push_str(newline);
            }

            for line in *start..=*end {
                replacement.push_str(self.lines.raw_line(line));
            }
        }

        let after = if self.blocks.is_empty() {
            if after_open || before_close {
                0
            } else {
                base.blank_lines()
            }
        } else {
            usize::from(!(attached_last || before_close))
        };

        for _ in 0..after {
            replacement.push_str(newline);
        }

        let original = &source[range];

        if replacement == original {
            return None;
        }

        let expected = if base == Spacing::Blank
            || (!self.blocks.is_empty() && !attached_last && !after_open && !before_close)
        {
            Spacing::Blank
        } else {
            Spacing::Tight
        };
        Some((replacement, expected))
    }
}

struct Formatter<'a> {
    source: &'a str,
    lines: &'a LineIndex<'a>,
    newline: &'a str,
    comments: CommentNesting,
    edits: Vec<Edit>,
}

impl Formatter<'_> {
    fn protected_lines(&self, scan: Range<usize>, start_line: usize, end_line: usize) -> Vec<bool> {
        let mut protected = vec![false; end_line - start_line];
        let bytes = self.source.as_bytes();
        let end = scan.end.min(bytes.len());
        let mut index = scan.start.min(bytes.len());
        let mut line = self.lines.line_of(index);
        let mut depth = 0usize;
        let nested = self.comments == CommentNesting::Nested;

        while index < end {
            let byte = bytes[index];

            if byte == b'\n' {
                if line >= start_line
                    && line < end_line
                    && depth > 0
                    && let Some(slot) = protected.get_mut(line - start_line)
                {
                    *slot = true;
                }

                line += 1;
                index += 1;
                continue;
            }

            let next = bytes.get(index + 1).copied();

            if depth == 0 {
                if byte == b'/' && next == Some(b'/') {
                    index += 2;

                    while index < end && bytes[index] != b'\n' {
                        index += 1;
                    }

                    continue;
                }

                if byte == b'/' && next == Some(b'*') {
                    depth = 1;
                    index += 2;
                    continue;
                }
            } else if byte == b'*' && next == Some(b'/') {
                depth = if nested { depth.saturating_sub(1) } else { 0 };
                index += 2;
                continue;
            } else if nested && byte == b'/' && next == Some(b'*') {
                depth += 1;
                index += 2;
                continue;
            }

            index += 1;
        }

        protected
    }

    fn push_gap(
        &mut self,
        previous_line: usize,
        next_line: usize,
        scan: Range<usize>,
        base: Spacing,
        kind: GapKind,
    ) {
        if next_line <= previous_line {
            return;
        }

        let range = self.lines.edit_range(previous_line + 1, next_line);
        let protected = self.protected_lines(scan, previous_line + 1, next_line);
        let blocks = GapBlocks::new(self.lines, previous_line + 1, next_line, &protected);
        let Some((replacement, expected)) = blocks.render(
            self.source,
            range.clone(),
            next_line,
            base,
            kind,
            self.newline,
        ) else {
            return;
        };

        let target_line = blocks.blocks.first().map_or(next_line, |(start, _)| *start);
        self.edits.push(Edit {
            range,
            replacement,
            change: Change {
                line: target_line + 1,
                expected,
            },
        });
    }

    fn guard(span: crate::lines::ByteSpan) -> (usize, usize) {
        let start = span.start;
        let end = span.end.saturating_sub(1).max(span.start);
        (start, end)
    }

    fn format_list(&mut self, list: &List) {
        if let Some(container) = list.container {
            let open_line = self.lines.line_of(container.open);
            let close_line = self.lines.line_of(container.close);

            if let Some(first) = list.items.first() {
                let first_start = self.lines.line_of(first.span.start);
                self.push_gap(
                    open_line,
                    first_start,
                    container.open + 1..first.span.start,
                    Spacing::Tight,
                    GapKind::AfterOpen,
                );
            } else {
                self.push_gap(
                    open_line,
                    close_line,
                    container.open + 1..container.close,
                    Spacing::Tight,
                    GapKind::EmptyContainer,
                );
            }

            if let Some(last) = list.items.last() {
                let (_, last_end) = Self::guard(last.span);
                let last_line = self.lines.line_of(last_end);
                self.push_gap(
                    last_line,
                    close_line,
                    last.span.end..container.close,
                    Spacing::Tight,
                    GapKind::BeforeClose,
                );
            }
        }

        for pair in list.items.windows(2) {
            let previous = pair[0];
            let next = pair[1];
            let (_, previous_end) = Self::guard(previous.span);
            let previous_line = self.lines.line_of(previous_end);
            let next_line = self.lines.line_of(next.span.start);
            self.push_gap(
                previous_line,
                next_line,
                previous.span.end..next.span.start,
                spacing(list.context, previous.kind, next.kind),
                GapKind::Between,
            );
        }
    }
}

pub(crate) fn format(
    lists: &[List],
    source: &str,
    lines: &LineIndex<'_>,
    newline: &str,
    comments: CommentNesting,
) -> Formatted {
    let mut formatter = Formatter {
        source,
        lines,
        newline,
        comments,
        edits: Vec::new(),
    };

    for list in lists {
        formatter.format_list(list);
    }

    formatter
        .edits
        .sort_by_key(|edit| (edit.range.start, edit.range.end));

    let mut output = String::with_capacity(source.len());
    let mut changes = Vec::new();
    let mut cursor = 0usize;

    for edit in formatter.edits {
        if edit.range.start < cursor {
            continue;
        }

        output.push_str(&source[cursor..edit.range.start]);
        output.push_str(&edit.replacement);
        cursor = edit.range.end;
        changes.push(edit.change);
    }

    output.push_str(&source[cursor..]);

    Formatted { output, changes }
}
