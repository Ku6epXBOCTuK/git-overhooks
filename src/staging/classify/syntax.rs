use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::ops::Range;

use crate::syntax::{NodeKind, SyntaxDiff, SyntaxNode};

use super::super::diff::Group;
use super::insertions::{add_blank_addition, add_blank_removals, line_insertion, middle_insertion};
use super::rename::rename_changes;
use super::{
    Change, ChangeKind, LineRanges, contained, intersects, line_number, normalize_changes,
    old_span_contains_point, overlaps,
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

pub(super) fn classify_parsed_group(
    group: &Group,
    old_source: &str,
    new_source: &str,
    diff: &SyntaxDiff,
) -> Vec<Change> {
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
