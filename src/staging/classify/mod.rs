use std::ops::Range;

mod insertions;
mod lines;
mod rename;
mod similarity;
mod syntax;

use crate::syntax::{NodeKind, SourceAnalysis};

use super::diff::Group;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChangeKind {
    Declaration,
    Import,
    Signature,
    Attribute,
    Destructuring,
    CallArguments,
    ArrayElements,
    MemberAccess,
    Rename,
    BlankLine,
    Line,
}

impl ChangeKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Declaration => "declaration",
            Self::Import => "import",
            Self::Signature => "signature",
            Self::Attribute => "attribute",
            Self::Destructuring => "destructuring",
            Self::CallArguments => "call arguments",
            Self::ArrayElements => "array elements",
            Self::MemberAccess => "member access",
            Self::Rename => "rename",
            Self::BlankLine => "blank line",
            Self::Line => "line",
        }
    }

    fn from_node(kind: NodeKind) -> Self {
        match kind {
            NodeKind::Declaration => Self::Declaration,
            NodeKind::Import => Self::Import,
            NodeKind::Signature => Self::Signature,
            NodeKind::Attribute => Self::Attribute,
            NodeKind::Destructuring => Self::Destructuring,
            NodeKind::CallArguments => Self::CallArguments,
            NodeKind::ArrayElements => Self::ArrayElements,
            NodeKind::MemberAccess => Self::MemberAccess,
            NodeKind::MacroBody | NodeKind::Function | NodeKind::Statement | NodeKind::Class => {
                Self::Declaration
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    pub(crate) kind: ChangeKind,
    pub(crate) old_span: Range<usize>,
    pub(super) new_span: Option<Range<usize>>,
    pub(crate) replacement: String,
    pub(crate) old_line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextEdit {
    pub(crate) old_span: Range<usize>,
    pub(crate) replacement: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Classification {
    pub(crate) changes: Vec<Change>,
    pub(crate) edits: Vec<TextEdit>,
}

impl Change {
    pub(super) fn edit(&self) -> TextEdit {
        TextEdit {
            old_span: self.old_span.clone(),
            replacement: self.replacement.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum HunkSide {
    Lines(Range<usize>),
    Boundary(usize),
}

impl HunkSide {
    fn affects(&self, span: &Range<usize>) -> bool {
        match self {
            Self::Lines(lines) => intersects(span, lines),
            Self::Boundary(point) => old_span_contains_point(span, *point),
        }
    }

    fn covers(&self, span: &Range<usize>) -> bool {
        match self {
            Self::Lines(lines) => contained(span, lines),
            Self::Boundary(_) => false,
        }
    }

    fn start(&self) -> usize {
        match self {
            Self::Lines(lines) => lines.start,
            Self::Boundary(point) => *point,
        }
    }

    fn range(&self) -> Range<usize> {
        match self {
            Self::Lines(lines) => lines.clone(),
            Self::Boundary(point) => *point..*point,
        }
    }
}

struct LineRanges {
    ranges: Vec<Range<usize>>,
}

impl LineRanges {
    fn new(source: &str) -> Self {
        let bytes = source.as_bytes();
        let mut ranges = Vec::new();
        let mut start = 0usize;

        while start < bytes.len() {
            let end = bytes[start..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(bytes.len(), |offset| start + offset);
            ranges.push(start..end);
            start = end + 1;
        }

        Self { ranges }
    }

    fn insertion_point(&self, source_len: usize, lines_before: usize) -> usize {
        if lines_before == 0 {
            0
        } else if let Some(range) = self.ranges.get(lines_before) {
            range.start
        } else {
            source_len
        }
    }

    fn side(&self, source: &str, start: usize, count: usize) -> HunkSide {
        if count == 0 {
            let point = self.insertion_point(source.len(), start);
            return HunkSide::Boundary(point);
        }

        let first = start.saturating_sub(1);
        let last = (start + count - 2).min(self.ranges.len().saturating_sub(1));
        let Some(first_range) = self.ranges.get(first) else {
            return HunkSide::Boundary(source.len());
        };
        let end = self.end_with_newline(source, last);
        HunkSide::Lines(first_range.start..end)
    }

    fn end_with_newline(&self, source: &str, line: usize) -> usize {
        let Some(range) = self.ranges.get(line) else {
            return source.len();
        };

        if range.end < source.len() {
            range.end + 1
        } else {
            range.end
        }
    }

    fn line_index(&self, offset: usize) -> usize {
        self.ranges
            .iter()
            .position(|range| range.start <= offset && offset <= range.end)
            .unwrap_or_else(|| self.ranges.len().saturating_sub(1))
    }

    fn full_line_with_newline(&self, source: &str, line: usize) -> Range<usize> {
        let Some(range) = self.ranges.get(line) else {
            return source.len()..source.len();
        };
        range.start..self.end_with_newline(source, line)
    }
}

pub(super) fn classify_group(
    group: &Group,
    old_source: &str,
    new_source: &str,
    analysis: &SourceAnalysis,
) -> Classification {
    let changes = match analysis {
        SourceAnalysis::Parsed { diff } => {
            return syntax::classify_parsed_group(group, old_source, new_source, diff);
        }
        SourceAnalysis::Fallback { old, new } => {
            lines::classify_fallback_group(group, old_source, new_source, old, new)
        }
        SourceAnalysis::Markup { old, new } => {
            lines::classify_fallback_group(group, old_source, new_source, old.file(), new.file())
        }
    };
    let edits = changes.iter().map(Change::edit).collect();
    Classification { changes, edits }
}

pub(super) fn normalize_edits(mut edits: Vec<TextEdit>) -> Vec<TextEdit> {
    edits.sort_by(|left, right| {
        left.old_span
            .start
            .cmp(&right.old_span.start)
            .then(left.old_span.end.cmp(&right.old_span.end))
    });
    let mut result: Vec<TextEdit> = Vec::new();

    for edit in edits {
        if edit.old_span.is_empty() && edit.replacement.is_empty() {
            continue;
        }

        if let Some(previous) = result.last_mut()
            && edit.old_span.start < previous.old_span.end
        {
            if previous.old_span.start <= edit.old_span.start
                && edit.old_span.end <= previous.old_span.end
            {
                continue;
            }

            if edit.old_span.start <= previous.old_span.start
                && previous.old_span.end <= edit.old_span.end
            {
                *previous = edit;
            }

            continue;
        }

        result.push(edit);
    }

    result
}

fn normalize_changes(mut changes: Vec<Change>) -> Vec<Change> {
    changes.sort_by(|left, right| {
        left.old_span
            .start
            .cmp(&right.old_span.start)
            .then(left.old_span.end.cmp(&right.old_span.end))
    });
    let mut result: Vec<Change> = Vec::new();

    for change in changes {
        if change.old_span.is_empty() && change.replacement.is_empty() {
            continue;
        }

        if let Some(previous) = result.last_mut()
            && change.old_span.start < previous.old_span.end
        {
            if previous.contains(&change) {
                continue;
            }

            if change.contains(previous) {
                *previous = change;
            }

            continue;
        }

        result.push(change);
    }

    result
}

trait SpanContains {
    fn contains(&self, change: &Change) -> bool;
}

impl SpanContains for Change {
    fn contains(&self, other: &Change) -> bool {
        self.old_span.start <= other.old_span.start && other.old_span.end <= self.old_span.end
    }
}

fn contained(inner: &Range<usize>, outer: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

fn intersects(span: &Range<usize>, context: &Range<usize>) -> bool {
    if context.start == context.end {
        return context.start < span.end && span.start <= context.start;
    }

    span.start < context.end && context.start < span.end
}

fn old_span_contains_point(span: &Range<usize>, point: usize) -> bool {
    span.start <= point && point < span.end
}

fn overlaps(left: &Range<usize>, right: &Range<usize>) -> bool {
    left.start < right.end && right.start < left.end
}

fn line_number(source: &str, offset: usize) -> usize {
    source[..offset.min(source.len())]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count()
        + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_for_insertion_is_boundary_at_line_start() {
        let lines = LineRanges::new("a\nb\n");
        assert_eq!(lines.side("a\nb\n", 1, 0), HunkSide::Boundary(2));
    }
}
