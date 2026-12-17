use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use crate::syntax::{
    CellKind, FileSyntax, NodeKind, SourceAnalysis, SourceToken, SyntaxDiff, SyntaxLine, SyntaxNode,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffKind {
    Insertion,
    Modification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MechanicalChanges {
    Allowed,
    Forbidden,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    pub(crate) kind: ChangeKind,
    pub(crate) old_span: Range<usize>,
    pub(crate) replacement: String,
    pub(crate) old_line: usize,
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

struct Classifier<'a> {
    group: &'a Group,
    diff: &'a SyntaxDiff,
    old_source: &'a str,
    new_source: &'a str,
    old_context: &'a Range<usize>,
    new_context: &'a Range<usize>,
    new_lines: &'a LineRanges,
}

impl Classifier<'_> {
    fn maximal_candidates(&self) -> Vec<usize> {
        let new_nodes = self.diff.new_model().nodes();
        let rejected = rejected_containers(self.diff, self.old_context);
        let mut candidates: Vec<usize> = new_nodes
            .iter()
            .enumerate()
            .filter(|(index, node)| {
                node.kind.is_editable()
                    && intersects(&node.span, self.new_context)
                    && !has_rejected_ancestor(*index, new_nodes, &rejected)
                    && accepts(
                        *index,
                        self.diff,
                        self.old_context,
                        self.old_source,
                        self.new_source,
                    )
            })
            .map(|(index, _)| index)
            .collect();

        candidates.sort_by_key(|&index| {
            (
                new_nodes[index].span.start,
                Reverse(new_nodes[index].span.end),
            )
        });
        let mut maximal: Vec<usize> = Vec::new();
        for index in candidates {
            let span = &new_nodes[index].span;
            if maximal.iter().any(|&kept| new_nodes[kept].contains(span)) {
                continue;
            }
            maximal.push(index);
        }
        maximal.sort_by_key(|&index| new_nodes[index].span.start);
        maximal
    }

    fn node_changes(&self, maximal: &[usize]) -> Vec<Change> {
        let old_nodes = self.diff.old_model().nodes();
        let new_nodes = self.diff.new_model().nodes();
        let mut changes = Vec::new();
        for &new_index in maximal {
            let new_node = &new_nodes[new_index];
            let kind = ChangeKind::from_node(new_node.kind);
            let diff_kind = if self.group.removed.is_empty() {
                DiffKind::Insertion
            } else {
                DiffKind::Modification
            };
            match decide_node(
                new_index,
                self.diff,
                self.old_context,
                self.new_context,
                diff_kind,
            ) {
                Decision::Replace { old_index } => {
                    let old_node = &old_nodes[old_index];
                    let replacement = self.new_source[new_node.span.clone()].to_string();
                    if self.old_source[old_node.span.clone()] == replacement {
                        continue;
                    }
                    changes.push(Change {
                        kind,
                        old_span: old_node.span.clone(),
                        replacement,
                        old_line: line_number(self.old_source, old_node.span.start),
                    });
                }
                Decision::InsertDeclaration => {
                    let Some(replacement) = line_insertion(
                        self.new_source,
                        self.new_lines,
                        &new_node.span,
                        self.new_context,
                    ) else {
                        continue;
                    };
                    let point = self.old_context.start;
                    changes.push(Change {
                        kind,
                        old_span: point..point,
                        replacement,
                        old_line: line_number(self.old_source, point),
                    });
                }
                Decision::InsertMiddle => {
                    if let Some((point, replacement)) = middle_insertion(
                        self.old_source,
                        self.new_source,
                        self.old_context,
                        self.new_context,
                        &new_node.span,
                    ) {
                        changes.push(Change {
                            kind,
                            old_span: point..point,
                            replacement,
                            old_line: line_number(self.old_source, point),
                        });
                    }
                }
            }
        }
        changes
    }
}

pub(super) fn classify_group(
    group: &Group,
    old_source: &str,
    new_source: &str,
    analysis: &SourceAnalysis,
) -> Vec<Change> {
    let diff = match analysis {
        SourceAnalysis::Parsed { diff } => diff,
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
    let classifier = Classifier {
        group,
        diff,
        old_source,
        new_source,
        old_context: &old_context,
        new_context: &new_context,
        new_lines: &new_lines,
    };
    let mut changes = classifier.node_changes(&classifier.maximal_candidates());

    changes.extend(rename_changes(diff, old_source, &old_context, &new_context));
    add_deletions(&mut changes, old_source, diff, &old_context, &old_lines);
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

enum Decision {
    Replace { old_index: usize },
    InsertDeclaration,
    InsertMiddle,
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
                old_span: old_range,
                replacement: new_text.to_string(),
                old_line,
            });
            break;
        }
    }
}

fn rejected_containers(diff: &SyntaxDiff, old_context: &Range<usize>) -> BTreeSet<usize> {
    let old_nodes = diff.old_model().nodes();
    let mut rejected = BTreeSet::new();
    for (index, node) in diff.new_model().nodes().iter().enumerate() {
        if !node.kind.is_container() {
            continue;
        }
        let is_new = match diff.paired_old(index) {
            Some(old_index) => !matches_context(&old_nodes[old_index].span, old_context),
            None => true,
        };
        if is_new {
            rejected.insert(index);
        }
    }
    rejected
}

fn has_rejected_ancestor(index: usize, nodes: &[SyntaxNode], rejected: &BTreeSet<usize>) -> bool {
    let mut parent = nodes[index].parent;
    while let Some(parent_index) = parent {
        if rejected.contains(&parent_index) {
            return true;
        }
        parent = nodes.get(parent_index).and_then(|node| node.parent);
    }
    false
}

fn accepts(
    index: usize,
    diff: &SyntaxDiff,
    old_context: &Range<usize>,
    old_source: &str,
    new_source: &str,
) -> bool {
    let new_node = &diff.new_model().nodes()[index];
    if new_node.kind.is_unconditional() {
        return true;
    }
    if new_node.kind == NodeKind::Attribute {
        return new_node
            .parent
            .and_then(|parent| diff.new_model().nodes().get(parent))
            .is_some();
    }
    let Some(old_index) = diff.paired_old(index) else {
        return false;
    };
    let old_node = &diff.old_model().nodes()[old_index];
    if !matches_context(&old_node.span, old_context) {
        return false;
    }
    if new_node.kind == NodeKind::CallArguments
        && !anchor_matches(old_node, new_node, old_source, new_source)
    {
        return false;
    }
    true
}

fn anchor_matches(
    old_node: &SyntaxNode,
    new_node: &SyntaxNode,
    old_source: &str,
    new_source: &str,
) -> bool {
    let (Some(old_anchor), Some(new_anchor)) = (&old_node.anchor, &new_node.anchor) else {
        return old_node.anchor.is_none() && new_node.anchor.is_none();
    };
    let Some(old_text) = old_source.get(old_anchor.clone()) else {
        return false;
    };
    let Some(new_text) = new_source.get(new_anchor.clone()) else {
        return false;
    };
    normalized_text(old_text) == normalized_text(new_text)
}

fn normalized_text(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn decide_node(
    new_index: usize,
    diff: &SyntaxDiff,
    old_context: &Range<usize>,
    new_context: &Range<usize>,
    diff_kind: DiffKind,
) -> Decision {
    let new_node = &diff.new_model().nodes()[new_index];
    if matches!(new_node.kind, NodeKind::Declaration | NodeKind::Import)
        && matches!(diff_kind, DiffKind::Insertion)
        && contained(&new_node.span, new_context)
    {
        return Decision::InsertDeclaration;
    }
    if let Some(old_index) = diff.paired_old(new_index) {
        let old_node = &diff.old_model().nodes()[old_index];
        if matches_context(&old_node.span, old_context) {
            return Decision::Replace { old_index };
        }
    }
    match new_node.kind {
        NodeKind::Declaration | NodeKind::Import => Decision::InsertDeclaration,
        _ => Decision::InsertMiddle,
    }
}

fn matches_context(span: &Range<usize>, context: &Range<usize>) -> bool {
    intersects(span, context)
        || (context.start == context.end && old_span_contains_point(span, context.start))
}

fn add_deletions(
    changes: &mut Vec<Change>,
    old_source: &str,
    diff: &SyntaxDiff,
    old_context: &Range<usize>,
    old_lines: &LineRanges,
) {
    if old_context.start == old_context.end {
        return;
    }
    for (index, old) in diff.old_model().nodes().iter().enumerate() {
        if !matches!(old.kind, NodeKind::Declaration | NodeKind::Import) {
            continue;
        }
        if diff.paired_new(index).is_some() {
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
            kind: ChangeKind::from_node(old.kind),
            old_span: start..end,
            replacement: String::new(),
            old_line: first_line + 1,
        });
    }
}

fn rename_changes(
    diff: &SyntaxDiff,
    old_source: &str,
    old_context_range: &Range<usize>,
    new_context_range: &Range<usize>,
) -> Vec<Change> {
    let old_tokens = context_tokens(diff.old_model().tokens(), old_context_range);
    let new_tokens = context_tokens(diff.new_model().tokens(), new_context_range);
    if old_tokens.is_empty() || new_tokens.is_empty() {
        return Vec::new();
    }
    let Some(substitutions) = token_substitutions(&old_tokens, &new_tokens) else {
        return Vec::new();
    };
    let Some(map) = RenameMap::new(
        &old_tokens,
        &new_tokens,
        &substitutions,
        diff.old_model().tokens(),
    ) else {
        return Vec::new();
    };
    substitutions
        .into_iter()
        .filter_map(|(old_index, new_index)| {
            let old_token = old_tokens[old_index];
            let new_token = new_tokens[new_index];
            if map.pairs.get(&old_token.text).map(String::as_str) != Some(new_token.text.as_str()) {
                return None;
            }
            Some(Change {
                kind: ChangeKind::Rename,
                old_span: old_token.span.clone(),
                replacement: new_token.text.clone(),
                old_line: line_number(old_source, old_token.span.start),
            })
        })
        .collect()
}

fn context_tokens<'a>(tokens: &'a [SourceToken], context: &Range<usize>) -> Vec<&'a SourceToken> {
    if context.start == context.end {
        return Vec::new();
    }
    tokens
        .iter()
        .filter(|token| context.start <= token.span.start && token.span.end <= context.end)
        .collect()
}

struct RenameMap {
    pairs: BTreeMap<String, String>,
}

impl RenameMap {
    fn new(
        old_tokens: &[&SourceToken],
        new_tokens: &[&SourceToken],
        substitutions: &[(usize, usize)],
        old_file_tokens: &[SourceToken],
    ) -> Option<Self> {
        if substitutions.is_empty() {
            return None;
        }
        let mut pairs = BTreeMap::new();
        let mut targets = BTreeSet::new();
        let mut old_used = vec![false; old_tokens.len()];
        let mut new_used = vec![false; new_tokens.len()];
        for &(old_index, new_index) in substitutions {
            let old_token = old_tokens.get(old_index)?;
            let new_token = new_tokens.get(new_index)?;
            if !old_token.renameable
                || !new_token.renameable
                || old_token.callee != new_token.callee
                || old_token.text == new_token.text
            {
                return None;
            }
            if let Some(existing) = pairs.get(&old_token.text) {
                if existing != &new_token.text {
                    return None;
                }
            } else {
                if targets.contains(&new_token.text) {
                    return None;
                }
                pairs.insert(old_token.text.clone(), new_token.text.clone());
                targets.insert(new_token.text.clone());
            }
            old_used[old_index] = true;
            new_used[new_index] = true;
        }
        for new_name in pairs.values() {
            if old_file_tokens.iter().any(|token| token.text == *new_name) {
                return None;
            }
        }
        for old_name in pairs.keys() {
            if old_tokens.iter().enumerate().any(|(index, token)| {
                token.renameable && token.text == *old_name && !old_used[index]
            }) {
                return None;
            }
        }
        for new_name in pairs.values() {
            if new_tokens.iter().enumerate().any(|(index, token)| {
                token.renameable && token.text == *new_name && !new_used[index]
            }) {
                return None;
            }
        }
        Some(Self { pairs })
    }
}

fn token_substitutions(
    old_tokens: &[&SourceToken],
    new_tokens: &[&SourceToken],
) -> Option<Vec<(usize, usize)>> {
    const INF: usize = usize::MAX / 4;
    let rows = old_tokens.len();
    let columns = new_tokens.len();
    if rows == 0 || columns == 0 || rows.saturating_mul(columns) > 4_000_000 {
        return Some(Vec::new());
    }
    let mut cost = vec![vec![INF; columns + 1]; rows + 1];
    cost[0][0] = 0;
    for row in 0..=rows {
        for column in 0..=columns {
            if row == 0 && column == 0 {
                continue;
            }
            let mut best = INF;
            if row > 0 && cost[row - 1][column] < INF {
                best = best.min(cost[row - 1][column] + 1);
            }
            if column > 0 && cost[row][column - 1] < INF {
                best = best.min(cost[row][column - 1] + 1);
            }
            if row > 0 && column > 0 && cost[row - 1][column - 1] < INF {
                let old = old_tokens[row - 1];
                let new = new_tokens[column - 1];
                let mutation = if old.text == new.text {
                    Some(0)
                } else if old.renameable && new.renameable && old.callee == new.callee {
                    Some(1)
                } else {
                    None
                };
                if let Some(mutation) = mutation {
                    best = best.min(cost[row - 1][column - 1] + mutation);
                }
            }
            cost[row][column] = best;
        }
    }
    let mut substitutions = Vec::new();
    let mut aligned_old = vec![false; rows];
    let mut aligned_new = vec![false; columns];
    let mut row = rows;
    let mut column = columns;
    while row > 0 || column > 0 {
        if row > 0
            && column > 0
            && old_tokens[row - 1].text == new_tokens[column - 1].text
            && cost[row][column] == cost[row - 1][column - 1]
        {
            aligned_old[row - 1] = true;
            aligned_new[column - 1] = true;
            row -= 1;
            column -= 1;
            continue;
        }
        if row > 0
            && column > 0
            && old_tokens[row - 1].renameable
            && new_tokens[column - 1].renameable
            && old_tokens[row - 1].callee == new_tokens[column - 1].callee
            && old_tokens[row - 1].text != new_tokens[column - 1].text
            && cost[row][column] == cost[row - 1][column - 1] + 1
        {
            aligned_old[row - 1] = true;
            aligned_new[column - 1] = true;
            substitutions.push((row - 1, column - 1));
            row -= 1;
            column -= 1;
            continue;
        }
        if column > 0 && cost[row][column] == cost[row][column - 1] + 1 {
            column -= 1;
            continue;
        }
        if row > 0 && cost[row][column] == cost[row - 1][column] + 1 {
            row -= 1;
            continue;
        }
        break;
    }
    if old_tokens
        .iter()
        .enumerate()
        .any(|(index, token)| token.renameable && !aligned_old[index])
        || new_tokens
            .iter()
            .enumerate()
            .any(|(index, token)| token.renameable && !aligned_new[index])
    {
        return None;
    }
    substitutions.reverse();
    Some(substitutions)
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

struct Heuristics<'a> {
    group: &'a Group,
    old: &'a FileSyntax,
    new: &'a FileSyntax,
    anchor_index: Option<usize>,
    anchor_call: bool,
    old_to_new: Vec<Option<usize>>,
    new_to_old: Vec<Option<usize>>,
    open_call: bool,
    group_call: bool,
}

impl<'a> Heuristics<'a> {
    fn new(group: &'a Group, old: &'a FileSyntax, new: &'a FileSyntax) -> Self {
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
        Self {
            group,
            old,
            new,
            anchor_index,
            anchor_call,
            old_to_new,
            new_to_old,
            open_call: false,
            group_call: false,
        }
    }

    fn decide_all(&mut self) -> Vec<bool> {
        let mut added = Vec::with_capacity(self.group.added.len());
        for (index, text) in self.group.added.iter().enumerate() {
            let new_index = (self.group.new_start + index).saturating_sub(1);
            added.push(self.accept_added(index, text, new_index));
        }
        added
    }

    fn accept_added(&mut self, index: usize, text: &str, new_index: usize) -> bool {
        if text.trim().is_empty() {
            return self.empty_accepted(index);
        }
        let Some(new_line) = self.new.lines.get(new_index) else {
            return false;
        };
        if new_line.whole {
            return true;
        }
        if new_line.signature.is_some() && new_line.has_mechanical() {
            return self.signature_accepted(index, new_index, new_line);
        }
        if let Some(old_position) = self.new_to_old[index]
            && let Some(old_line) = self.old.lines.get(
                self.group
                    .old_start
                    .saturating_add(old_position)
                    .saturating_sub(1),
            )
        {
            let mut accepted = pair_accepts(old_line, new_line, MechanicalChanges::Forbidden);
            if !accepted && self.group_call && old_line.text.trim() == new_line.text.trim() {
                accepted = true;
            }
            if accepted {
                if new_line.call_start || new_line.call_end {
                    self.group_call = true;
                }
                self.open_call = new_line.call_end;
            }
            return accepted;
        }
        let continuation = new_line.call_start && argument_line(new_line);
        let in_existing_call =
            self.open_call || (self.group.removed.is_empty() && self.anchor_call);
        if continuation && in_existing_call {
            self.group_call = true;
            self.open_call = new_line.call_end;
            return true;
        }
        false
    }

    fn empty_accepted(&self, index: usize) -> bool {
        let single = self.group.removed.is_empty() && self.group.added.len() == 1;
        let adjacent_whole = |offset: Option<usize>| {
            offset.is_some_and(|other| {
                let line = (self.group.new_start + other).saturating_sub(1);
                self.new.lines.get(line).is_some_and(|line| line.whole)
            })
        };
        let before = index.checked_sub(1);
        let after = (index + 1 < self.group.added.len()).then_some(index + 1);
        single || adjacent_whole(before) || adjacent_whole(after)
    }

    fn signature_accepted(&self, index: usize, new_index: usize, new_line: &SyntaxLine) -> bool {
        if let Some(old_position) = self.new_to_old[index]
            && let Some(old_line) = self.old.lines.get(
                self.group
                    .old_start
                    .saturating_add(old_position)
                    .saturating_sub(1),
            )
        {
            if signature_matches(self.old, old_line, self.new, new_line) {
                pair_accepts(old_line, new_line, MechanicalChanges::Allowed)
            } else {
                pair_accepts(old_line, new_line, MechanicalChanges::Forbidden)
            }
        } else if let Some(new_signature) = new_line
            .signature
            .and_then(|signature| self.new.signatures.get(signature))
        {
            new_signature.decl_line != new_index
                && self
                    .anchor_index
                    .and_then(|anchor| self.old.lines.get(anchor))
                    .is_some_and(|old_line| {
                        signature_matches(self.old, old_line, self.new, new_line)
                    })
        } else {
            false
        }
    }
}

fn decide_heuristics(group: &Group, old: &FileSyntax, new: &FileSyntax) -> Vec<FallbackEdit> {
    let mut heuristics = Heuristics::new(group, old, new);
    let added = heuristics.decide_all();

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
                || heuristics.old_to_new[index].is_some_and(|new_index| added[new_index])
        })
        .collect();

    FallbackEdit::from_lines(
        group,
        &removed,
        &added,
        &heuristics.old_to_new,
        &heuristics.new_to_old,
    )
}

fn inside_call(line: &SyntaxLine, index: usize) -> bool {
    let mut depth = line.paren_depth.cast_signed();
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

fn pair_accepts(old: &SyntaxLine, new: &SyntaxLine, mechanical: MechanicalChanges) -> bool {
    if has_unscoped_identifier_rename(old, new) {
        return false;
    }
    let mechanical = matches!(mechanical, MechanicalChanges::Allowed);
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

fn has_unscoped_identifier_rename(old: &SyntaxLine, new: &SyntaxLine) -> bool {
    let (old_skeleton, old_identifiers) = line_spelling(&old.text);
    let (new_skeleton, new_identifiers) = line_spelling(&new.text);
    if old_skeleton != new_skeleton || old_identifiers.len() != new_identifiers.len() {
        return false;
    }
    for ((old_name, old_at), (new_name, new_at)) in old_identifiers.iter().zip(&new_identifiers) {
        if old_name == new_name {
            continue;
        }
        let allowed = inside_call(old, *old_at)
            || inside_call(new, *new_at)
            || char_before(&old.text, *old_at) == Some('.')
            || char_before(&new.text, *new_at) == Some('.')
            || followed_by_call(&old.text, *old_at, old_name.chars().count())
            || followed_by_call(&new.text, *new_at, new_name.chars().count());
        if !allowed {
            return true;
        }
    }
    false
}

fn followed_by_call(text: &str, index: usize, len: usize) -> bool {
    text.chars()
        .skip(index + len)
        .find(|ch| !ch.is_whitespace())
        == Some('(')
}

fn char_before(text: &str, index: usize) -> Option<char> {
    index
        .checked_sub(1)
        .and_then(|before| text.chars().nth(before))
}

fn line_spelling(text: &str) -> (String, Vec<(String, usize)>) {
    let chars: Vec<char> = text.chars().collect();
    let mut skeleton = String::new();
    let mut identifiers = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_alphabetic() || matches!(ch, '_' | '$') {
            let start = index;
            let mut identifier = String::new();
            while index < chars.len() {
                let next = chars[index];
                if next.is_alphanumeric() || matches!(next, '_' | '$') {
                    identifier.push(next);
                    index += 1;
                } else {
                    break;
                }
            }
            identifiers.push((identifier, start));
        } else {
            skeleton.push(ch);
            index += 1;
        }
    }
    (skeleton, identifiers)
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
