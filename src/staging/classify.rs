use crate::syntax::{self, CellKind, FileSyntax, SourceAnalysis, SourceRules, SyntaxLine};

use super::diff::Group;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Edit {
    Remove { line: usize },
    Replace { line: usize, text: String },
    Insert { after: usize, text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Decision {
    edits: Vec<Edit>,
}

impl Decision {
    pub(super) fn from_lines(
        group: &Group,
        removed: &[bool],
        added: &[bool],
        old_to_new: &[Option<usize>],
        new_to_old: &[Option<usize>],
    ) -> Self {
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
                        edits.push(Edit::Replace {
                            line,
                            text: text.clone(),
                        });
                    }
                }
                None => edits.push(Edit::Remove { line }),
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
            edits.push(Edit::Insert {
                after,
                text: text.clone(),
            });
        }
        Self { edits }
    }

    pub(super) fn any(&self) -> bool {
        !self.edits.is_empty()
    }

    pub(super) fn removes(&self) -> bool {
        self.edits
            .iter()
            .any(|edit| !matches!(edit, Edit::Insert { .. }))
    }

    pub(super) fn adds(&self) -> bool {
        self.edits
            .iter()
            .any(|edit| !matches!(edit, Edit::Remove { .. }))
    }

    pub(super) fn apply_to(&self, edit: &mut super::index::FileEdit) {
        for operation in &self.edits {
            match operation {
                Edit::Remove { line } => {
                    edit.remove.insert(*line);
                }
                Edit::Replace { line, text } => {
                    edit.remove.insert(*line);
                    edit.replace.insert(*line, text.clone());
                }
                Edit::Insert { after, text } => {
                    edit.insert.entry(*after).or_default().push(text.clone());
                }
            }
        }
    }
}

const MAX_LCS_CELLS: usize = 4_000_000;

pub(super) struct CharChange {
    removed: Option<(usize, char)>,
    added: Option<(usize, char)>,
}

pub(super) fn char_changes(a: &str, b: &str) -> Option<Vec<CharChange>> {
    let left: Vec<char> = a.chars().collect();
    let right: Vec<char> = b.chars().collect();
    if left.len().saturating_mul(right.len()) > MAX_LCS_CELLS {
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

pub(super) fn pair_accepts(old: &SyntaxLine, new: &SyntaxLine, mechanical: bool) -> bool {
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
    if left.len().saturating_mul(right.len()) > MAX_LCS_CELLS {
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

fn structured_decision(group: &Group, removed: Vec<bool>, added: Vec<bool>) -> Decision {
    let (old_to_new, new_to_old) = align_lines(&group.removed, &group.added);
    Decision::from_lines(group, &removed, &added, &old_to_new, &new_to_old)
}

pub(super) fn decide(group: &Group, analysis: &SourceAnalysis) -> Decision {
    match analysis {
        SourceAnalysis::Parsed { old, new } => {
            let (removed, added) = syntax::classify(
                group.old_start,
                group.new_start,
                &group.removed,
                &group.added,
                old,
                new,
            );
            structured_decision(group, removed, added)
        }
        SourceAnalysis::Lines { rules, old, new } => match rules {
            SourceRules::Rust | SourceRules::JsTs | SourceRules::Markup => {
                decide_heuristics(group, old, new)
            }
        },
    }
}

fn decide_heuristics(group: &Group, old: &FileSyntax, new: &FileSyntax) -> Decision {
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
            added.push(true);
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

    // NOTE: a group with added lines is a replacement; its removed lines are not deletions.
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

    Decision::from_lines(group, &removed, &added, &old_to_new, &new_to_old)
}
