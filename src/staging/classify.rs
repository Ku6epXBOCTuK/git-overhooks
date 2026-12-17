use std::cmp::Reverse;
use std::ops::Range;

use crate::syntax::{CellKind, Construct, ConstructKind, FileSyntax, SourceAnalysis, SyntaxLine};

use super::diff::Group;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Declaration,
    Import,
    Signature,
    Attribute,
    Destructuring,
    CallArguments,
    ArrayElements,
    MemberAccess,
    BlankLine,
    Line,
}

impl ChangeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Declaration => "declaration",
            Self::Import => "import",
            Self::Signature => "signature",
            Self::Attribute => "attribute",
            Self::Destructuring => "destructuring",
            Self::CallArguments => "call arguments",
            Self::ArrayElements => "array elements",
            Self::MemberAccess => "member access",
            Self::BlankLine => "blank line",
            Self::Line => "line",
        }
    }

    fn from_construct(kind: ConstructKind) -> Self {
        match kind {
            ConstructKind::Declaration => Self::Declaration,
            ConstructKind::Import => Self::Import,
            ConstructKind::Signature => Self::Signature,
            ConstructKind::Attribute => Self::Attribute,
            ConstructKind::Destructuring => Self::Destructuring,
            ConstructKind::CallArguments => Self::CallArguments,
            ConstructKind::ArrayElements => Self::ArrayElements,
            ConstructKind::MemberAccess => Self::MemberAccess,
            ConstructKind::MacroBody
            | ConstructKind::Function
            | ConstructKind::Statement
            | ConstructKind::Class => Self::Declaration,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub old_span: Range<usize>,
    pub replacement: String,
    pub old_line: usize,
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
                .map(|offset| start + offset)
                .unwrap_or(bytes.len());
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

    fn context(&self, source: &str, start: usize, count: usize) -> Range<usize> {
        if count == 0 {
            let point = self.insertion_point(source.len(), start);
            return point..point;
        }
        let first = start.saturating_sub(1);
        let last = (start + count - 2).min(self.ranges.len().saturating_sub(1));
        let Some(first_range) = self.ranges.get(first) else {
            return source.len()..source.len();
        };
        let end = self.end_with_newline(source, last);
        first_range.start..end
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
) -> Vec<Change> {
    let (old_constructs, new_constructs) = match analysis {
        SourceAnalysis::Parsed { old, new } => {
            (old.constructs().to_vec(), new.constructs().to_vec())
        }
        SourceAnalysis::Fallback { old, new } => {
            return classify_fallback_group(group, old_source, new_source, old, new);
        }
        SourceAnalysis::Markup { old, new } => {
            return classify_fallback_group(group, old_source, new_source, old.file(), new.file());
        }
    };
    let old_lines = LineRanges::new(old_source);
    let new_lines = LineRanges::new(new_source);
    let old_context = old_lines.context(old_source, group.old_start, group.removed.len());
    let new_context = new_lines.context(new_source, group.new_start, group.added.len());

    let rejected = rejected_containers(
        group,
        &new_constructs,
        &old_constructs,
        &old_context,
        &new_context,
    );

    let mut candidates: Vec<usize> = new_constructs
        .iter()
        .enumerate()
        .filter(|(index, construct)| {
            construct.kind.is_editable()
                && intersects(&construct.span, &new_context)
                && !has_rejected_ancestor(*index, &new_constructs, &rejected)
                && accepts(construct, &new_constructs, &old_constructs, &old_context)
        })
        .map(|(index, _)| index)
        .collect();

    candidates.sort_by_key(|&index| {
        (
            new_constructs[index].span.start,
            Reverse(new_constructs[index].span.end),
        )
    });
    let mut maximal: Vec<usize> = Vec::new();
    for index in candidates {
        let span = &new_constructs[index].span;
        if maximal
            .iter()
            .any(|&kept| new_constructs[kept].contains(span))
        {
            continue;
        }
        maximal.push(index);
    }
    maximal.sort_by_key(|&index| new_constructs[index].span.start);

    let mut used_old = vec![false; old_constructs.len()];
    let mut changes = Vec::new();
    for new_index in maximal {
        let new_construct = &new_constructs[new_index];
        let kind = ChangeKind::from_construct(new_construct.kind);
        let old_index = find_old_pair(
            new_construct,
            &old_constructs,
            &mut used_old,
            &old_context,
            group.removed.is_empty(),
            &new_context,
        );
        if let Some(old_index) = old_index {
            let old_construct = &old_constructs[old_index];
            let replacement = new_source[new_construct.span.clone()].to_string();
            if old_source[old_construct.span.clone()] == replacement {
                continue;
            }
            changes.push(Change {
                kind,
                old_span: old_construct.span.clone(),
                replacement,
                old_line: line_number(old_source, old_construct.span.start),
            });
            continue;
        }
        match new_construct.kind {
            ConstructKind::Declaration | ConstructKind::Import => {
                let Some(replacement) =
                    line_insertion(new_source, &new_lines, &new_construct.span, &new_context)
                else {
                    continue;
                };
                let point = old_context.start;
                changes.push(Change {
                    kind,
                    old_span: point..point,
                    replacement,
                    old_line: line_number(old_source, point),
                });
            }
            _ => {
                if let Some((point, replacement)) = middle_insertion(
                    old_source,
                    new_source,
                    &old_context,
                    &new_context,
                    &new_construct.span,
                ) {
                    changes.push(Change {
                        kind,
                        old_span: point..point,
                        replacement,
                        old_line: line_number(old_source, point),
                    });
                }
            }
        }
    }

    add_deletions(
        &mut changes,
        old_source,
        &old_constructs,
        &used_old,
        &old_context,
        &old_lines,
    );

    add_blank_removals(&mut changes, group, old_source, &old_lines);
    add_blank_addition(
        &mut changes,
        group,
        old_source,
        new_source,
        &old_context,
        &new_context,
    );
    add_whitespace_changes(
        &mut changes,
        group,
        old_source,
        new_source,
        &old_lines,
        &new_lines,
    );

    normalize_changes(changes)
}

fn add_whitespace_changes(
    changes: &mut Vec<Change>,
    group: &Group,
    old_source: &str,
    new_source: &str,
    old_lines: &LineRanges,
    new_lines: &LineRanges,
) {
    let mut used_new = vec![false; group.added.len()];
    for (old_offset, _) in group.removed.iter().enumerate() {
        let old_line = group.old_start + old_offset;
        let Some(old_range) = old_line
            .checked_sub(1)
            .and_then(|index| old_lines.ranges.get(index))
            .cloned()
        else {
            continue;
        };
        let old_text = old_source[old_range.clone()].trim();
        if old_text.is_empty() {
            continue;
        }
        if changes
            .iter()
            .any(|change| overlaps(&change.old_span, &old_range))
        {
            continue;
        }
        for (new_offset, _) in group.added.iter().enumerate() {
            if used_new[new_offset] {
                continue;
            }
            let new_line = group.new_start + new_offset;
            let Some(new_range) = new_line
                .checked_sub(1)
                .and_then(|index| new_lines.ranges.get(index))
                .cloned()
            else {
                continue;
            };
            let new_text = &new_source[new_range];
            if new_text.trim() != old_text || &old_source[old_range.clone()] == new_text {
                continue;
            }
            used_new[new_offset] = true;
            changes.push(Change {
                kind: ChangeKind::Line,
                old_span: old_range.clone(),
                replacement: new_text.to_string(),
                old_line,
            });
            break;
        }
    }
}

fn rejected_containers(
    group: &Group,
    new_constructs: &[Construct],
    old_constructs: &[Construct],
    old_context: &Range<usize>,
    new_context: &Range<usize>,
) -> Vec<bool> {
    let mut rejected = vec![false; new_constructs.len()];
    for (index, construct) in new_constructs.iter().enumerate() {
        if !construct.kind.is_container() {
            continue;
        }
        let is_new = if let Some(key) = &construct.key {
            !old_constructs.iter().any(|old| {
                old.kind == construct.kind
                    && old.key.as_deref() == Some(key.as_str())
                    && intersects(&old.span, old_context)
            })
        } else if group.removed.is_empty() {
            contained(&construct.span, new_context)
        } else {
            !old_constructs
                .iter()
                .any(|old| old.kind == construct.kind && intersects(&old.span, old_context))
        };
        if is_new {
            rejected[index] = true;
        }
    }
    rejected
}

fn has_rejected_ancestor(index: usize, constructs: &[Construct], rejected: &[bool]) -> bool {
    let mut parent = constructs[index].parent;
    while let Some(parent_index) = parent {
        if rejected.get(parent_index).copied().unwrap_or(false) {
            return true;
        }
        parent = constructs
            .get(parent_index)
            .and_then(|construct| construct.parent);
    }
    false
}

fn accepts(
    construct: &Construct,
    new_constructs: &[Construct],
    old_constructs: &[Construct],
    old_context: &Range<usize>,
) -> bool {
    if construct.kind.is_unconditional() {
        return true;
    }
    if construct.kind == ConstructKind::Attribute {
        return construct
            .parent
            .and_then(|parent| new_constructs.get(parent))
            .is_some();
    }
    let Some(key) = &construct.key else {
        return false;
    };
    old_constructs.iter().any(|old| {
        old.kind == construct.kind
            && old.key.as_deref() == Some(key.as_str())
            && intersects(&old.span, old_context)
    })
}

fn find_old_pair(
    construct: &Construct,
    old_constructs: &[Construct],
    used: &mut [bool],
    old_context: &Range<usize>,
    old_is_insertion: bool,
    new_context: &Range<usize>,
) -> Option<usize> {
    if matches!(
        construct.kind,
        ConstructKind::Declaration | ConstructKind::Import
    ) && old_is_insertion
        && contained(&construct.span, new_context)
    {
        return None;
    }
    let mut best: Option<(usize, usize)> = None;
    for (index, old) in old_constructs.iter().enumerate() {
        if used[index] || old.kind != construct.kind {
            continue;
        }
        if let (Some(left), Some(right)) = (&construct.key, &old.key)
            && left != right
        {
            continue;
        }
        let matches_context = intersects(&old.span, old_context)
            || (old_context.start == old_context.end
                && old_span_contains_point(&old.span, old_context.start));
        if !matches_context {
            continue;
        }
        if construct.kind == ConstructKind::MemberAccess {
            let score = old.span.len();
            if best.is_none_or(|(_, current)| score > current) {
                best = Some((index, score));
            }
        } else {
            used[index] = true;
            return Some(index);
        }
    }
    if let Some((index, _)) = best {
        used[index] = true;
        return Some(index);
    }
    None
}

fn add_deletions(
    changes: &mut Vec<Change>,
    old_source: &str,
    old_constructs: &[Construct],
    used_old: &[bool],
    old_context: &Range<usize>,
    old_lines: &LineRanges,
) {
    if old_context.start == old_context.end {
        return;
    }
    for (index, old) in old_constructs.iter().enumerate() {
        if used_old[index] {
            continue;
        }
        if !matches!(old.kind, ConstructKind::Declaration | ConstructKind::Import) {
            continue;
        }
        if !intersects(&old.span, old_context) {
            continue;
        }
        let first_line = old_lines.line_index(old.span.start);
        let last_line = old_lines.line_index(old.span.end.saturating_sub(1));
        let start = old_lines
            .full_line_with_newline(old_source, first_line)
            .start;
        let end = old_lines.full_line_with_newline(old_source, last_line).end;
        changes.push(Change {
            kind: ChangeKind::from_construct(old.kind),
            old_span: start..end,
            replacement: String::new(),
            old_line: first_line + 1,
        });
    }
}

fn add_blank_removals(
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
            replacement: String::new(),
            old_line: line,
        });
    }
}

fn add_blank_addition(
    changes: &mut Vec<Change>,
    group: &Group,
    old_source: &str,
    new_source: &str,
    old_context: &Range<usize>,
    new_context: &Range<usize>,
) {
    if !group.removed.is_empty() || group.added.len() != 1 || !group.added[0].trim().is_empty() {
        return;
    }
    let point = old_context.start;
    let replacement = new_source[new_context.clone()].to_string();
    if replacement.is_empty() {
        return;
    }
    changes.push(Change {
        kind: ChangeKind::BlankLine,
        old_span: point..point,
        replacement,
        old_line: line_number(old_source, point),
    });
}

fn line_insertion(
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

fn middle_insertion(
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

#[derive(Debug, Clone, PartialEq, Eq)]
enum FallbackEdit {
    Remove { line: usize },
    Replace { line: usize, text: String },
    Insert { after: usize, text: String },
}

impl FallbackEdit {
    fn from_lines(
        group: &Group,
        removed: &[bool],
        added: &[bool],
        old_to_new: &[Option<usize>],
        new_to_old: &[Option<usize>],
    ) -> Vec<Self> {
        let mut edits = Vec::new();
        for (index, take) in removed.iter().copied().enumerate() {
            if !take {
                continue;
            }
            let line = group.old_start + index;
            match old_to_new.get(index).copied().flatten() {
                Some(new_index) => {
                    if added.get(new_index).copied().unwrap_or(false)
                        && let Some(text) = group.added.get(new_index)
                    {
                        edits.push(Self::Replace {
                            line,
                            text: text.clone(),
                        });
                    }
                }
                None => edits.push(Self::Remove { line }),
            }
        }
        let fallback = if group.removed.is_empty() {
            group.old_start
        } else {
            group.old_start.saturating_sub(1)
        };
        for (index, text) in group.added.iter().enumerate() {
            if !added.get(index).copied().unwrap_or(false)
                || new_to_old.get(index).copied().flatten().is_some()
            {
                continue;
            }
            let after = (0..index)
                .rev()
                .find_map(|previous| {
                    new_to_old
                        .get(previous)
                        .copied()
                        .flatten()
                        .map(|position| group.old_start + position)
                })
                .unwrap_or(fallback);
            edits.push(Self::Insert {
                after,
                text: text.clone(),
            });
        }
        edits
    }
}

fn classify_fallback_group(
    group: &Group,
    old_source: &str,
    new_source: &str,
    old: &FileSyntax,
    new: &FileSyntax,
) -> Vec<Change> {
    let edits = decide_heuristics(group, old, new);
    if edits.is_empty() {
        return Vec::new();
    }
    let old_lines = LineRanges::new(old_source);
    let mut changes = Vec::new();
    for edit in edits {
        match edit {
            FallbackEdit::Remove { line } => {
                let Some(line_index) = line.checked_sub(1) else {
                    continue;
                };
                let span = old_lines.full_line_with_newline(old_source, line_index);
                changes.push(Change {
                    kind: ChangeKind::Line,
                    old_span: span,
                    replacement: String::new(),
                    old_line: line,
                });
            }
            FallbackEdit::Replace { line, text } => {
                let Some(range) = old_lines.ranges.get(line.saturating_sub(1)) else {
                    continue;
                };
                if old_source[range.clone()] == text {
                    continue;
                }
                changes.push(Change {
                    kind: ChangeKind::Line,
                    old_span: range.clone(),
                    replacement: text,
                    old_line: line,
                });
            }
            FallbackEdit::Insert { after, text } => {
                let point = if after == 0 {
                    0
                } else {
                    old_lines.end_with_newline(old_source, after - 1)
                };
                let replacement = format!("{text}\n");
                changes.push(Change {
                    kind: ChangeKind::Line,
                    old_span: point..point,
                    replacement,
                    old_line: after + 1,
                });
            }
        }
    }
    let _ = new_source;
    normalize_changes(changes)
}

fn decide_heuristics(group: &Group, old: &FileSyntax, new: &FileSyntax) -> Vec<FallbackEdit> {
    let anchor_index = if group.removed.is_empty() {
        group.old_start.checked_sub(1)
    } else if group.old_start > 0 {
        Some(group.old_start + group.removed.len() - 2)
    } else {
        None
    };
    let anchor_call = anchor_index
        .and_then(|index| old.lines.get(index))
        .is_some_and(|line| line.call_end);
    let (old_to_new, new_to_old) = align_lines(&group.removed, &group.added);
    let mut open_call = false;
    let mut group_call = false;
    let mut added = Vec::with_capacity(group.added.len());
    for (index, text) in group.added.iter().enumerate() {
        let new_index = (group.new_start + index).saturating_sub(1);
        if text.trim().is_empty() {
            let single = group.removed.is_empty() && group.added.len() == 1;
            let adjacent_whole = |offset: Option<usize>| {
                offset.is_some_and(|other| {
                    let line = (group.new_start + other).saturating_sub(1);
                    new.lines.get(line).is_some_and(|line| line.whole)
                })
            };
            let before = index.checked_sub(1);
            let after = (index + 1 < group.added.len()).then_some(index + 1);
            added.push(single || adjacent_whole(before) || adjacent_whole(after));
            continue;
        }
        let Some(new_line) = new.lines.get(new_index) else {
            added.push(false);
            continue;
        };
        if new_line.whole {
            added.push(true);
            continue;
        }
        if new_line.signature.is_some() && new_line.has_mechanical() {
            let accepted = if let Some(old_position) = new_to_old[index]
                && let Some(old_line) = old.lines.get(
                    group
                        .old_start
                        .saturating_add(old_position)
                        .saturating_sub(1),
                ) {
                if signature_matches(old, old_line, new, new_line) {
                    pair_accepts(old_line, new_line, true)
                } else {
                    pair_accepts(old_line, new_line, false)
                }
            } else if let Some(new_signature) = new_line
                .signature
                .and_then(|signature| new.signatures.get(signature))
            {
                new_signature.decl_line != new_index
                    && anchor_index
                        .and_then(|anchor| old.lines.get(anchor))
                        .is_some_and(|old_line| signature_matches(old, old_line, new, new_line))
            } else {
                false
            };
            added.push(accepted);
            continue;
        }
        if let Some(old_position) = new_to_old[index]
            && let Some(old_line) = old.lines.get(
                group
                    .old_start
                    .saturating_add(old_position)
                    .saturating_sub(1),
            )
        {
            let mut accepted = pair_accepts(old_line, new_line, false);
            if !accepted && group_call && old_line.text.trim() == new_line.text.trim() {
                accepted = true;
            }
            if accepted {
                if new_line.call_start || new_line.call_end {
                    group_call = true;
                }
                open_call = new_line.call_end;
            }
            added.push(accepted);
            continue;
        }
        let continuation = new_line.call_start && argument_line(new_line);
        let in_existing_call = open_call || (group.removed.is_empty() && anchor_call);
        if continuation && in_existing_call {
            group_call = true;
            open_call = new_line.call_end;
            added.push(true);
            continue;
        }
        added.push(false);
    }

    let whole_replacement = !group.added.is_empty()
        && group.removed.len() != group.added.len()
        && added.iter().all(|take| *take);
    let removed: Vec<bool> = group
        .removed
        .iter()
        .enumerate()
        .map(|(index, old)| {
            group.added.is_empty()
                || old.trim().is_empty()
                || whole_replacement
                || old_to_new[index].is_some_and(|new_index| added[new_index])
        })
        .collect();

    FallbackEdit::from_lines(group, &removed, &added, &old_to_new, &new_to_old)
}

fn inside_call(line: &SyntaxLine, index: usize) -> bool {
    let mut depth = line.paren_depth as isize;
    for (at, ch) in line.text.chars().take(index).enumerate() {
        if line.cells.get(at) != Some(&CellKind::Code) {
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
    }
    depth > 0
}

fn inside_string(line: &SyntaxLine, index: usize) -> bool {
    line.cells.get(index) == Some(&CellKind::String)
}

fn digit_in_identifier(text: &str, index: usize) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let before = index.checked_sub(1).and_then(|at| chars.get(at));
    let after = chars.get(index + 1);
    [before, after]
        .into_iter()
        .flatten()
        .any(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '$'))
}

fn field_char(line: &SyntaxLine, index: usize, ch: char) -> bool {
    if ch == '.' {
        return true;
    }
    if ch.is_ascii_digit() {
        return digit_in_identifier(&line.text, index) || inside_string(line, index);
    }
    ch.is_alphanumeric() || matches!(ch, '_' | '$')
}

fn argument_char(line: &SyntaxLine, index: usize, ch: char) -> bool {
    if ch.is_ascii_digit() {
        return digit_in_identifier(&line.text, index)
            || inside_call(line, index)
            || inside_string(line, index);
    }
    if ch.is_alphanumeric() || matches!(ch, '_' | '$') {
        return inside_call(line, index);
    }
    if ch == '(' {
        return true;
    }
    matches!(
        ch,
        '.' | ',' | '\'' | '"' | '`' | ':' | '#' | '@' | '/' | ' ' | '&' | '(' | ')' | '[' | ']'
    ) && inside_call(line, index)
}

fn argument_line(line: &SyntaxLine) -> bool {
    !line.text.trim().is_empty()
        && line
            .text
            .chars()
            .enumerate()
            .all(|(at, ch)| argument_char(line, at, ch))
}

fn pair_accepts(old: &SyntaxLine, new: &SyntaxLine, mechanical: bool) -> bool {
    char_changes(&old.text, &new.text).is_some_and(|changes| {
        changes.into_iter().all(|change| {
            let removed_ok = change.removed.is_none_or(|(at, ch)| {
                (mechanical && old.mechanical.get(at).copied().unwrap_or(false))
                    || argument_char(old, at, ch)
                    || field_char(old, at, ch)
            });
            let added_ok = change.added.is_none_or(|(at, ch)| {
                (mechanical && new.mechanical.get(at).copied().unwrap_or(false))
                    || argument_char(new, at, ch)
                    || field_char(new, at, ch)
            });
            removed_ok && added_ok
        })
    })
}

struct CharChange {
    removed: Option<(usize, char)>,
    added: Option<(usize, char)>,
}

fn char_changes(a: &str, b: &str) -> Option<Vec<CharChange>> {
    let left: Vec<char> = a.chars().collect();
    let right: Vec<char> = b.chars().collect();
    if left.len().saturating_mul(right.len()) > 4_000_000 {
        return None;
    }
    let mut dp = vec![vec![0usize; right.len() + 1]; left.len() + 1];

    for i in 1..=left.len() {
        for j in 1..=right.len() {
            dp[i][j] = if left[i - 1] == right[j - 1] {
                dp[i - 1][j - 1] + 1
            } else {
                dp[i - 1][j].max(dp[i][j - 1])
            };
        }
    }

    let mut changes = Vec::new();
    let (mut i, mut j) = (left.len(), right.len());
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && left[i - 1] == right[j - 1] {
            i -= 1;
            j -= 1;
        } else if j > 0 && (i == 0 || dp[i][j - 1] >= dp[i - 1][j]) {
            changes.push(CharChange {
                removed: None,
                added: Some((j - 1, right[j - 1])),
            });
            j -= 1;
        } else {
            changes.push(CharChange {
                removed: Some((i - 1, left[i - 1])),
                added: None,
            });
            i -= 1;
        }
    }
    Some(changes)
}

fn line_similarity(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.trim().chars().collect();
    let right: Vec<char> = right.trim().chars().collect();
    if left.is_empty() || right.is_empty() {
        return 0;
    }
    if left == right {
        return 1000;
    }
    let longest = left.len().max(right.len());
    if left.len().saturating_mul(right.len()) > 4_000_000 {
        return 0;
    }
    let mut dp = vec![0usize; right.len() + 1];
    for &a in &left {
        let mut diagonal = 0;
        for j in 1..=right.len() {
            let previous = dp[j];
            if a == right[j - 1] {
                dp[j] = diagonal + 1;
            } else if dp[j - 1] > dp[j] {
                dp[j] = dp[j - 1];
            }
            diagonal = previous;
        }
    }
    let common = dp[right.len()];
    if common * 10 < longest * 3 {
        0
    } else {
        common * 1000 / longest
    }
}

fn align_lines(old: &[String], new: &[String]) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    let rows = old.len();
    let columns = new.len();
    let mut weights = vec![vec![0usize; columns]; rows];
    let mut score = vec![vec![0usize; columns + 1]; rows + 1];
    for row in 0..rows {
        for column in 0..columns {
            let weight = line_similarity(&old[row], &new[column]);
            weights[row][column] = weight;
            let mut best = score[row][column + 1].max(score[row + 1][column]);
            if weight > 0 {
                best = best.max(score[row][column] + weight);
            }
            score[row + 1][column + 1] = best;
        }
    }
    let mut old_to_new = vec![None; rows];
    let mut new_to_old = vec![None; columns];
    let mut row = rows;
    let mut column = columns;
    while row > 0 || column > 0 {
        if row > 0
            && column > 0
            && weights[row - 1][column - 1] > 0
            && score[row][column] == score[row - 1][column - 1] + weights[row - 1][column - 1]
        {
            old_to_new[row - 1] = Some(column - 1);
            new_to_old[column - 1] = Some(row - 1);
            row -= 1;
            column -= 1;
        } else if row > 0 && score[row][column] == score[row - 1][column] {
            row -= 1;
        } else {
            column -= 1;
        }
    }
    let leftover_old: Vec<usize> = (0..rows)
        .filter(|index| old_to_new[*index].is_none())
        .collect();
    let leftover_new: Vec<usize> = (0..columns)
        .filter(|index| new_to_old[*index].is_none())
        .collect();
    if leftover_old.len() == leftover_new.len() {
        for (old_index, new_index) in leftover_old.into_iter().zip(leftover_new) {
            old_to_new[old_index] = Some(new_index);
            new_to_old[new_index] = Some(old_index);
        }
    }
    (old_to_new, new_to_old)
}

fn signature_matches(
    old: &FileSyntax,
    old_line: &SyntaxLine,
    new: &FileSyntax,
    new_line: &SyntaxLine,
) -> bool {
    let (Some(old_index), Some(new_index)) = (old_line.signature, new_line.signature) else {
        return false;
    };
    let Some(old_signature) = old.signatures.get(old_index) else {
        return false;
    };
    let Some(new_signature) = new.signatures.get(new_index) else {
        return false;
    };
    old_signature.name == new_signature.name && old_signature.kind == new_signature.kind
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

    #[test]
    fn context_for_insertion_is_line_start() {
        let lines = LineRanges::new("a\nb\n");
        let point = lines.insertion_point(4, 1);
        assert_eq!(point, 2);
        assert_eq!(lines.context("a\nb\n", 1, 0), 2..2);
    }
}
