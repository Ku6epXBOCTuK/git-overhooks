use std::collections::BTreeMap;
use std::ops::Range;

use super::{SourceToken, SyntaxModel, SyntaxNode};

#[derive(Debug, Clone)]
pub(crate) struct HunkPairs {
    old_to_new: Vec<Option<usize>>,
    new_to_old: Vec<Option<usize>>,
}

impl HunkPairs {
    pub(crate) fn paired_old(&self, new_index: usize) -> Option<usize> {
        self.new_to_old.get(new_index).copied().flatten()
    }

    pub(crate) fn paired_new(&self, old_index: usize) -> Option<usize> {
        self.old_to_new.get(old_index).copied().flatten()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SyntaxDiff {
    old: SyntaxModel,
    new: SyntaxModel,
    old_to_new: Vec<Option<usize>>,
}

impl SyntaxDiff {
    pub(crate) fn new(
        old_source: &str,
        new_source: &str,
        old: SyntaxModel,
        new: SyntaxModel,
    ) -> Self {
        let mut old_to_new = vec![None; old.nodes().len()];
        let old_children = children(old.nodes());
        let new_children = children(new.nodes());
        let old_root = old.nodes().len();
        let new_root = new.nodes().len();
        align_children(
            old_source,
            new_source,
            &old,
            &new,
            &old_children[old_root],
            &new_children[new_root],
            &old_children,
            &new_children,
            &mut old_to_new,
        );
        Self {
            old,
            new,
            old_to_new,
        }
    }

    pub(crate) fn old_model(&self) -> &SyntaxModel {
        &self.old
    }

    pub(crate) fn new_model(&self) -> &SyntaxModel {
        &self.new
    }

    pub(crate) fn pairs_in(
        &self,
        old_affected: impl Fn(&Range<usize>) -> bool,
        new_affected: impl Fn(&Range<usize>) -> bool,
    ) -> HunkPairs {
        let old_nodes = self.old.nodes();
        let new_nodes = self.new.nodes();
        let mut old_to_new = vec![None; old_nodes.len()];
        let mut new_to_old = vec![None; new_nodes.len()];

        for (old_index, old_node) in old_nodes.iter().enumerate() {
            let Some(new_index) = self.old_to_new[old_index] else {
                continue;
            };

            if !old_affected(&old_node.span) || !new_affected(&new_nodes[new_index].span) {
                continue;
            }

            old_to_new[old_index] = Some(new_index);
            new_to_old[new_index] = Some(old_index);
        }

        HunkPairs {
            old_to_new,
            new_to_old,
        }
    }
}

fn children(nodes: &[SyntaxNode]) -> Vec<Vec<usize>> {
    let mut children = vec![Vec::new(); nodes.len() + 1];
    let root = nodes.len();

    for (index, node) in nodes.iter().enumerate() {
        children[node.parent.unwrap_or(root)].push(index);
    }

    children
}

#[expect(
    clippy::too_many_arguments,
    reason = "aligns two syntax models with their node and child indexes"
)]
fn align_children(
    old_source: &str,
    new_source: &str,
    old: &SyntaxModel,
    new: &SyntaxModel,
    old_indices: &[usize],
    new_indices: &[usize],
    old_children: &[Vec<usize>],
    new_children: &[Vec<usize>],
    old_to_new: &mut [Option<usize>],
) {
    let align = align_node_sequence(old_source, new_source, old, new, old_indices, new_indices);

    for (old_position, new_position) in align {
        let old_index = old_indices[old_position];
        let new_index = new_indices[new_position];
        old_to_new[old_index] = Some(new_index);
        align_children(
            old_source,
            new_source,
            old,
            new,
            &old_children[old_index],
            &new_children[new_index],
            old_children,
            new_children,
            old_to_new,
        );
    }
}

fn align_node_sequence(
    old_source: &str,
    new_source: &str,
    old: &SyntaxModel,
    new: &SyntaxModel,
    old_indices: &[usize],
    new_indices: &[usize],
) -> Vec<(usize, usize)> {
    let rows = old_indices.len();
    let columns = new_indices.len();

    if rows == 0 || columns == 0 {
        return Vec::new();
    }

    let mut weights = vec![vec![0u64; columns]; rows];
    let mut score = vec![vec![0u64; columns + 1]; rows + 1];

    for row in 0..rows {
        for column in 0..columns {
            let weight = node_similarity(
                old_source,
                new_source,
                old,
                new,
                &old.nodes()[old_indices[row]],
                &new.nodes()[new_indices[column]],
            );
            weights[row][column] = weight;
            let mut best = score[row][column + 1].max(score[row + 1][column]);

            if weight > 0 {
                best = best.max(score[row][column] + weight);
            }

            score[row + 1][column + 1] = best;
        }
    }

    let mut pairs = Vec::new();
    let mut row = rows;
    let mut column = columns;

    while row > 0 && column > 0 {
        if weights[row - 1][column - 1] > 0
            && score[row][column] == score[row - 1][column - 1] + weights[row - 1][column - 1]
        {
            pairs.push((row - 1, column - 1));
            row -= 1;
            column -= 1;
        } else if score[row][column] == score[row - 1][column] {
            row -= 1;
        } else {
            column -= 1;
        }
    }

    pairs.reverse();
    pairs
}

fn node_similarity(
    old_source: &str,
    new_source: &str,
    old: &SyntaxModel,
    new: &SyntaxModel,
    old_node: &SyntaxNode,
    new_node: &SyntaxNode,
) -> u64 {
    if old_node.kind != new_node.kind {
        return 0;
    }

    match (&old_node.anchor, &new_node.anchor) {
        (None, None) => {}
        (Some(old_anchor), Some(new_anchor)) => {
            let old_anchor_text = normalized(&old_source[old_anchor.clone()]);
            let new_anchor_text = normalized(&new_source[new_anchor.clone()]);

            if old_anchor_text != new_anchor_text {
                return 0;
            }
        }
        _ => return 0,
    }

    if old_source[old_node.span.clone()] == new_source[new_node.span.clone()] {
        return 1_000_000 + old_node.span.len() as u64;
    }

    let old_tokens = tokens_in(old.tokens(), &old_node.span);
    let new_tokens = tokens_in(new.tokens(), &new_node.span);

    if old_tokens.is_empty() || new_tokens.is_empty() {
        return 0;
    }

    let exact = lcs_len(
        &old_tokens
            .iter()
            .map(|token| token.text.as_str())
            .collect::<Vec<_>>(),
        &new_tokens
            .iter()
            .map(|token| token.text.as_str())
            .collect::<Vec<_>>(),
    );
    let old_shape: Vec<&str> = old_tokens
        .iter()
        .map(|token| {
            if token.renameable {
                "#"
            } else {
                token.text.as_str()
            }
        })
        .collect();
    let new_shape: Vec<&str> = new_tokens
        .iter()
        .map(|token| {
            if token.renameable {
                "#"
            } else {
                token.text.as_str()
            }
        })
        .collect();
    let shape = lcs_len(&old_shape, &new_shape);
    let score = exact as u64 * 100 + shape as u64 + new_tokens.len() as u64;

    if exact == 0 && shape == 0 {
        0
    } else {
        score.max(1)
    }
}

fn normalized(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn tokens_in<'a>(tokens: &'a [SourceToken], span: &std::ops::Range<usize>) -> Vec<&'a SourceToken> {
    tokens
        .iter()
        .filter(|token| span.start <= token.span.start && token.span.end <= span.end)
        .collect()
}

fn lcs_len(left: &[&str], right: &[&str]) -> usize {
    if left.is_empty() || right.is_empty() {
        return 0;
    }

    if left.len().saturating_mul(right.len()) > 1_000_000 {
        let mut counts = BTreeMap::new();

        for item in right {
            *counts.entry(*item).or_insert(0usize) += 1;
        }

        let mut common = 0usize;

        for item in left {
            if let Some(count) = counts.get_mut(item)
                && *count > 0
            {
                *count -= 1;
                common += 1;
            }
        }

        return common;
    }

    let mut dp = vec![0usize; right.len() + 1];

    for item in left {
        let mut diagonal = 0usize;

        for (index, other) in right.iter().enumerate() {
            let previous = dp[index + 1];

            if item == other {
                dp[index + 1] = diagonal + 1;
            } else if dp[index] > dp[index + 1] {
                dp[index + 1] = dp[index];
            }

            diagonal = previous;
        }
    }

    dp[right.len()]
}
