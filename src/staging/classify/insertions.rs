use std::ops::Range;

use super::super::diff::Group;
use super::{Change, ChangeKind, HunkSide, LineRanges, contained, line_number, overlaps};

pub(super) fn add_blank_removals(
    changes: &mut Vec<Change>,
    group: &Group,
    old_source: &str,
    old_lines: &LineRanges,
) {
    for (offset, text) in group.removed.iter().enumerate() {
        if !text.trim().is_empty() {
            continue;
        }

        let line = group.old_start + offset;
        let Some(line_index) = line.checked_sub(1) else {
            continue;
        };
        let span = old_lines.full_line_with_newline(old_source, line_index);

        if changes
            .iter()
            .any(|change| overlaps(&change.old_span, &span))
        {
            continue;
        }

        changes.push(Change {
            kind: ChangeKind::BlankLine,
            old_span: span,
            new_span: None,
            replacement: String::new(),
            old_line: line,
        });
    }
}

pub(super) fn add_blank_addition(
    changes: &mut Vec<Change>,
    group: &Group,
    old_source: &str,
    new_source: &str,
    old_side: &HunkSide,
    new_side: &HunkSide,
) {
    if !group.removed.is_empty() || group.added.len() != 1 || !group.added[0].trim().is_empty() {
        return;
    }

    let HunkSide::Boundary(point) = old_side else {
        return;
    };
    let HunkSide::Lines(new_lines) = new_side else {
        return;
    };
    let replacement = new_source[new_lines.clone()].to_string();

    if replacement.is_empty() {
        return;
    }

    changes.push(Change {
        kind: ChangeKind::BlankLine,
        old_span: *point..*point,
        new_span: None,
        replacement,
        old_line: line_number(old_source, *point),
    });
}

pub(super) fn line_insertion(
    new_source: &str,
    new_lines: &LineRanges,
    span: &Range<usize>,
    new_context: &Range<usize>,
) -> Option<String> {
    if span.start >= span.end {
        return None;
    }

    let mut first = new_lines.line_index(span.start);
    let mut last = new_lines.line_index(span.end.saturating_sub(1));

    while first > 0 {
        let range = new_lines.full_line_with_newline(new_source, first - 1);

        if !new_source[range.clone()].trim().is_empty() || !contained(&range, new_context) {
            break;
        }

        first -= 1;
    }

    while last + 1 < new_lines.ranges.len() {
        let range = new_lines.full_line_with_newline(new_source, last + 1);

        if !new_source[range.clone()].trim().is_empty() || !contained(&range, new_context) {
            break;
        }

        last += 1;
    }

    let start = new_lines.full_line_with_newline(new_source, first).start;
    let end = new_lines.full_line_with_newline(new_source, last).end;
    Some(new_source[start..end].to_string())
}

pub(super) fn middle_insertion(
    old_source: &str,
    new_source: &str,
    old_context: &Range<usize>,
    new_context: &Range<usize>,
    span: &Range<usize>,
) -> Option<(usize, String)> {
    let old_text = &old_source[old_context.clone()];
    let new_text = &new_source[new_context.clone()];
    let prefix = common_prefix(old_text, new_text);
    let suffix = common_suffix(&old_text[prefix..], &new_text[prefix..]);
    let old_middle_start = old_context.start + prefix;
    let old_middle_end = old_context.end - suffix;
    let new_middle_start = new_context.start + prefix;
    let new_middle_end = new_context.end - suffix;

    if old_middle_start != old_middle_end {
        return None;
    }

    if span.start < new_middle_start || span.end > new_middle_end {
        return None;
    }

    let replacement = new_source[new_middle_start..new_middle_end].to_string();

    if replacement.is_empty() {
        return None;
    }

    Some((old_middle_start, replacement))
}

fn common_prefix(left: &str, right: &str) -> usize {
    let mut length = 0usize;

    for (a, b) in left.chars().zip(right.chars()) {
        if a != b {
            break;
        }

        length += a.len_utf8();
    }

    length
}

fn common_suffix(left: &str, right: &str) -> usize {
    let mut length = 0usize;

    for (a, b) in left.chars().rev().zip(right.chars().rev()) {
        if a != b {
            break;
        }

        length += a.len_utf8();
    }

    length
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_prefix_and_suffix_ignore_shared_overlap() {
        assert_eq!(common_prefix("old", "new"), 0);
        assert_eq!(common_suffix("old", "new"), 0);
        assert_eq!(common_prefix("abc", "abd"), 2);
        assert_eq!(common_suffix("abc", "xbc"), 2);
    }
}
