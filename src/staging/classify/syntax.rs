use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::ops::Range;

use crate::syntax::{NodeKind, SyntaxDiff, SyntaxModel, SyntaxNode};

use super::super::diff::Group;
use super::insertions::{add_blank_addition, add_blank_removals, line_insertion, middle_insertion};
use super::rename::rename_changes;
use super::{
    Change, ChangeKind, Classification, LineRanges, TextEdit, contained, intersects, line_number,
    normalize_changes, normalize_edits, old_span_contains_point, overlaps,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffKind {
    Insertion,
    Modification,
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
                        new_span: Some(new_node.span.clone()),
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
                        new_span: None,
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
                            new_span: None,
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

pub(super) fn classify_parsed_group(
    group: &Group,
    old_source: &str,
    new_source: &str,
    diff: &SyntaxDiff,
) -> Classification {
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
    let changes = normalize_changes(changes);
    let edits = materialize(
        &changes,
        diff,
        old_source,
        new_source,
        &old_context,
        &new_context,
    );
    Classification { changes, edits }
}

fn materialize(
    changes: &[Change],
    diff: &SyntaxDiff,
    old_source: &str,
    new_source: &str,
    old_context: &Range<usize>,
    new_context: &Range<usize>,
) -> Vec<TextEdit> {
    let mut edits: Vec<TextEdit> = changes.iter().map(Change::edit).collect();
    edits.extend(lift_edits(
        changes,
        diff,
        old_source,
        new_source,
        old_context,
        new_context,
    ));
    normalize_edits(edits)
}

fn lift_edits(
    changes: &[Change],
    diff: &SyntaxDiff,
    old_source: &str,
    new_source: &str,
    old_context: &Range<usize>,
    new_context: &Range<usize>,
) -> Vec<TextEdit> {
    let old_model = diff.old_model();
    let new_model = diff.new_model();
    let old_nodes = old_model.nodes();
    let new_nodes = new_model.nodes();
    let mut edits = Vec::new();
    for (new_index, new_node) in new_nodes.iter().enumerate() {
        if !new_node.kind.is_materialization_unit() {
            continue;
        }
        let Some(old_index) = diff.paired_old(new_index) else {
            continue;
        };
        let old_node = &old_nodes[old_index];
        if old_node.kind != new_node.kind
            || !matches_context(&old_node.span, old_context)
            || !matches_context(&new_node.span, new_context)
            || old_node.span.is_empty()
            || new_node.span.is_empty()
        {
            continue;
        }
        if changes.iter().any(|change| {
            change.kind == ChangeKind::BlankLine
                && (overlaps(&change.old_span, &old_node.span)
                    || (change.old_span.is_empty()
                        && old_node.span.start <= change.old_span.start
                        && change.old_span.start < old_node.span.end))
        }) {
            continue;
        }
        let mut covered = Vec::new();
        let mut invalid = false;
        for change in changes {
            let Some(new_span) = &change.new_span else {
                continue;
            };
            if change.old_span.is_empty() {
                if old_node.span.start <= change.old_span.start
                    && change.old_span.start < old_node.span.end
                {
                    invalid = true;
                    break;
                }
                continue;
            }
            if !overlaps(&change.old_span, &old_node.span) {
                continue;
            }
            if !contained(&change.old_span, &old_node.span) || !contained(new_span, &new_node.span)
            {
                invalid = true;
                break;
            }
            covered.push((change.old_span.clone(), new_span.clone()));
        }
        if invalid {
            continue;
        }
        covered.sort_by_key(|(old, _)| old.start);
        if covered
            .windows(2)
            .any(|pair| pair[0].1.start >= pair[1].1.start)
        {
            continue;
        }
        let old_covered: Vec<Range<usize>> = covered.iter().map(|(old, _)| old.clone()).collect();
        let new_covered: Vec<Range<usize>> = covered.iter().map(|(_, new)| new.clone()).collect();
        let Some(old_tokens) =
            uncovered_segments(old_model, old_source, &old_node.span, &old_covered)
        else {
            continue;
        };
        let Some(new_tokens) =
            uncovered_segments(new_model, new_source, &new_node.span, &new_covered)
        else {
            continue;
        };
        if old_tokens != new_tokens {
            continue;
        }
        let Some(layout_changed) = gaps_layout_changed(
            &covered,
            old_source,
            new_source,
            &old_node.span,
            &new_node.span,
        ) else {
            continue;
        };
        if !layout_changed {
            continue;
        }
        edits.push(TextEdit {
            old_span: old_node.span.clone(),
            replacement: new_source[new_node.span.clone()].to_string(),
        });
    }
    edits
}

fn uncovered_segments<'a>(
    model: &SyntaxModel,
    source: &'a str,
    span: &Range<usize>,
    covered: &[Range<usize>],
) -> Option<Vec<&'a str>> {
    let mut segments = Vec::new();
    for segment in model.significant() {
        if !intersects(segment, span) {
            continue;
        }
        if !contained(segment, span) {
            return None;
        }
        let mut is_covered = false;
        for cover in covered {
            if overlaps(segment, cover) {
                if contained(segment, cover) {
                    is_covered = true;
                    break;
                }
                return None;
            }
        }
        if !is_covered {
            segments.push(&source[segment.clone()]);
        }
    }
    Some(segments)
}

fn gaps_layout_changed(
    covered: &[(Range<usize>, Range<usize>)],
    old_source: &str,
    new_source: &str,
    old_span: &Range<usize>,
    new_span: &Range<usize>,
) -> Option<bool> {
    let mut old_cursor = old_span.start;
    let mut new_cursor = new_span.start;
    let mut changed = false;
    for (old_cover, new_cover) in covered {
        if old_cover.start < old_cursor || new_cover.start < new_cursor {
            return None;
        }
        let old_gap = &old_source[old_cursor..old_cover.start];
        let new_gap = &new_source[new_cursor..new_cover.start];
        if old_gap != new_gap {
            if blank_line_count(old_gap) != blank_line_count(new_gap) {
                return None;
            }
            changed = true;
        }
        old_cursor = old_cover.end;
        new_cursor = new_cover.end;
    }
    let old_gap = &old_source[old_cursor..old_span.end];
    let new_gap = &new_source[new_cursor..new_span.end];
    if old_gap != new_gap {
        if blank_line_count(old_gap) != blank_line_count(new_gap) {
            return None;
        }
        changed = true;
    }
    Some(changed)
}

fn blank_line_count(text: &str) -> usize {
    let parts: Vec<&str> = text.split('\n').collect();
    parts
        .iter()
        .skip(1)
        .take(parts.len().saturating_sub(2))
        .filter(|part| part.trim().is_empty())
        .count()
}

enum Decision {
    Replace { old_index: usize },
    InsertDeclaration,
    InsertMiddle,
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
            new_span: None,
            replacement: String::new(),
            old_line: first_line + 1,
        });
    }
}
