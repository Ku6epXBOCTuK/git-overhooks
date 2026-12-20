use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use crate::syntax::{SourceToken, SyntaxDiff};

use super::{Change, ChangeKind, line_number};

pub(super) fn rename_changes(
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
                new_span: Some(new_token.span.clone()),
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
