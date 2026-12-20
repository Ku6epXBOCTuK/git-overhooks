use crate::syntax::{CellKind, FileSyntax, SyntaxLine};

use super::super::diff::Group;
use super::similarity::{align_lines, char_before, char_changes, followed_by_call, line_spelling};
use super::{Change, ChangeKind, LineRanges, normalize_changes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MechanicalChanges {
    Allowed,
    Forbidden,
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

pub(super) fn classify_fallback_group(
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
                    new_span: None,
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
                    new_span: None,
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
                    new_span: None,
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
