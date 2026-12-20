pub(super) fn followed_by_call(text: &str, index: usize, len: usize) -> bool {
    text.chars()
        .skip(index + len)
        .find(|ch| !ch.is_whitespace())
        == Some('(')
}

pub(super) fn char_before(text: &str, index: usize) -> Option<char> {
    index
        .checked_sub(1)
        .and_then(|before| text.chars().nth(before))
}

pub(super) fn line_spelling(text: &str) -> (String, Vec<(String, usize)>) {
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

pub(super) struct CharChange {
    pub(super) removed: Option<(usize, char)>,
    pub(super) added: Option<(usize, char)>,
}

pub(super) fn char_changes(a: &str, b: &str) -> Option<Vec<CharChange>> {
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

pub(super) fn line_similarity(left: &str, right: &str) -> usize {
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

pub(super) fn align_lines(
    old: &[String],
    new: &[String],
) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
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
