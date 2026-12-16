mod rust;
mod script;

use std::ops::Range;

use crate::staging::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionKind {
    Declaration,
    Import,
    Attribute,
    Destructuring,
    Signature,
    CallArguments,
    ArrayElements,
    MemberAccess,
}

impl RegionKind {
    fn is_unconditional(self) -> bool {
        matches!(
            self,
            Self::Declaration
                | Self::Import
                | Self::Attribute
                | Self::Destructuring
                | Self::MemberAccess
        )
    }
}

#[derive(Debug, Clone)]
pub struct Region {
    pub kind: RegionKind,
    pub span: Range<usize>,
    pub key: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub span: Range<usize>,
    pub text: String,
    pub comment: bool,
}

#[derive(Debug, Clone)]
pub struct SyntaxModel {
    regions: Vec<Region>,
    tokens: Vec<Token>,
    lines: Vec<(usize, usize)>,
    source_len: usize,
}

impl SyntaxModel {
    pub fn new(source: &str, regions: Vec<Region>, tokens: Vec<Token>) -> Self {
        Self {
            regions,
            tokens,
            lines: line_bounds(source),
            source_len: source.len(),
        }
    }

    fn context(&self, start_line: usize, count: usize) -> Range<usize> {
        if count > 0 && start_line > 0 {
            let first = start_line - 1;
            let last = (first + count - 1).min(self.lines.len().saturating_sub(1));
            if let (Some((start, _)), Some((_, end))) =
                (self.lines.get(first), self.lines.get(last))
            {
                return *start..*end;
            }
        }
        let point = if start_line == 0 {
            0
        } else {
            self.lines
                .get(start_line - 1)
                .map(|(_, end)| *end)
                .unwrap_or(self.source_len)
        };
        point..point
    }

    fn tokens_in(&self, range: &Range<usize>) -> Vec<usize> {
        self.tokens
            .iter()
            .enumerate()
            .filter(|(_, token)| intersects(&token.span, range))
            .map(|(index, _)| index)
            .collect()
    }

    fn line_of(&self, offset: usize) -> usize {
        self.lines
            .binary_search_by(|(start, end)| {
                if offset < *start {
                    std::cmp::Ordering::Greater
                } else if offset > *end {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .map(|index| index + 1)
            .unwrap_or(0)
    }

    fn regions_with_key(&self, key: &str) -> impl Iterator<Item = &Region> {
        self.regions
            .iter()
            .filter(move |region| region.key.as_deref() == Some(key))
    }
}

fn line_bounds(source: &str) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    let mut start = 0usize;
    let bytes = source.as_bytes();
    while start < bytes.len() {
        let end = bytes[start..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map(|offset| start + offset)
            .unwrap_or(bytes.len());
        result.push((start, end));
        start = end + 1;
    }
    result
}

fn intersects(span: &Range<usize>, context: &Range<usize>) -> bool {
    if context.start == context.end {
        span.start <= context.start && context.start <= span.end
    } else {
        span.start < context.end && context.start < span.end
    }
}

pub fn parse(source: &str, language: Language, file: &str) -> Option<SyntaxModel> {
    match language {
        Language::Rust => rust::parse(source),
        Language::Script => script::parse(source, file),
        Language::Other => None,
    }
}

pub fn classify(
    old_start: usize,
    new_start: usize,
    removed: &[String],
    added: &[String],
    old: &SyntaxModel,
    new: &SyntaxModel,
) -> Option<(Vec<bool>, Vec<bool>)> {
    let old_context = old.context(old_start, removed.len());
    let new_context = new.context(new_start, added.len());
    let old_tokens = old.tokens_in(&old_context);
    let new_tokens = new.tokens_in(&new_context);
    let old_links = lcs_matches(&old.tokens, &old_tokens, &new.tokens, &new_tokens);
    let new_links = lcs_matches(&new.tokens, &new_tokens, &old.tokens, &old_tokens);
    if old_links.iter().all(Option::is_some) && new_links.iter().all(Option::is_some) {
        return Some((vec![true; removed.len()], vec![true; added.len()]));
    }

    let old_accepted = old_links
        .iter()
        .enumerate()
        .map(|(position, link)| {
            link.is_none()
                .then(|| accepted_token(&old.tokens[old_tokens[position]], old, new, &new_context))
        })
        .collect::<Vec<_>>();
    let new_accepted = new_links
        .iter()
        .enumerate()
        .map(|(position, link)| {
            link.is_none()
                .then(|| accepted_token(&new.tokens[new_tokens[position]], new, old, &old_context))
        })
        .collect::<Vec<_>>();

    let old_direct = direct_lines(removed, old_start, old, &old_tokens, &old_accepted);
    let new_direct = direct_lines(added, new_start, new, &new_tokens, &new_accepted);
    let old_decision = resolve_lines(
        Side {
            lines: removed,
            start: old_start,
            model: old,
            tokens: &old_tokens,
            links: &old_links,
            direct: &old_direct,
        },
        Other {
            tokens: &new_tokens,
            model: new,
            start: new_start,
            len: added.len(),
            direct: &new_direct,
        },
    );
    let new_decision = resolve_lines(
        Side {
            lines: added,
            start: new_start,
            model: new,
            tokens: &new_tokens,
            links: &new_links,
            direct: &new_direct,
        },
        Other {
            tokens: &old_tokens,
            model: old,
            start: old_start,
            len: removed.len(),
            direct: &old_direct,
        },
    );
    Some((old_decision, new_decision))
}

struct Side<'a> {
    lines: &'a [String],
    start: usize,
    model: &'a SyntaxModel,
    tokens: &'a [usize],
    links: &'a [Option<usize>],
    direct: &'a [Option<bool>],
}

struct Other<'a> {
    tokens: &'a [usize],
    model: &'a SyntaxModel,
    start: usize,
    len: usize,
    direct: &'a [Option<bool>],
}

fn direct_lines(
    lines: &[String],
    start: usize,
    model: &SyntaxModel,
    hunk_tokens: &[usize],
    accepted: &[Option<bool>],
) -> Vec<Option<bool>> {
    lines
        .iter()
        .enumerate()
        .map(|(offset, text)| {
            if text.trim().is_empty() {
                return Some(true);
            }
            let line_span = model.context(start + offset, 1);
            let changed = hunk_tokens
                .iter()
                .enumerate()
                .filter(|(_, token_index)| {
                    intersects(&model.tokens[**token_index].span, &line_span)
                })
                .filter_map(|(position, _)| accepted[position])
                .collect::<Vec<_>>();
            if changed.is_empty() {
                None
            } else {
                Some(changed.iter().all(|value| *value))
            }
        })
        .collect()
}

fn resolve_lines(side: Side<'_>, other: Other<'_>) -> Vec<bool> {
    side.lines
        .iter()
        .enumerate()
        .map(|(offset, text)| {
            if text.trim().is_empty() {
                return true;
            }
            if let Some(decision) = side.direct.get(offset).copied().flatten() {
                return decision;
            }
            let line_span = side.model.context(side.start + offset, 1);
            for (position, token_index) in side.tokens.iter().enumerate() {
                if !intersects(&side.model.tokens[*token_index].span, &line_span) {
                    continue;
                }
                let Some(other_position) = side.links[position] else {
                    continue;
                };
                let other_index = other.tokens[other_position];
                let other_line = other
                    .model
                    .line_of(other.model.tokens[other_index].span.start);
                if let Some(relative) = other_line.checked_sub(other.start)
                    && relative < other.len
                    && other.direct.get(relative).copied().flatten() == Some(false)
                {
                    return false;
                }
            }
            true
        })
        .collect()
}

fn accepted_token(
    token: &Token,
    own: &SyntaxModel,
    other: &SyntaxModel,
    other_context: &Range<usize>,
) -> bool {
    if token.comment {
        return false;
    }
    let mut keyed = false;
    for region in &own.regions {
        if !contains(&region.span, &token.span) {
            continue;
        }
        if region.kind.is_unconditional() {
            return true;
        }
        if let Some(key) = &region.key
            && other
                .regions_with_key(key)
                .any(|candidate| intersects(&candidate.span, other_context))
        {
            keyed = true;
        }
    }
    keyed
}

fn contains(outer: &Range<usize>, inner: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

fn token_matches(left: &Token, right: &Token) -> bool {
    left.comment == right.comment && left.text == right.text
}

fn lcs_matches(
    left_tokens: &[Token],
    left_indices: &[usize],
    right_tokens: &[Token],
    right_indices: &[usize],
) -> Vec<Option<usize>> {
    let rows = left_indices.len();
    let columns = right_indices.len();
    let mut links = vec![None; rows];
    if rows == 0 || columns == 0 {
        return links;
    }
    if rows.saturating_mul(columns) > 4_000_000 {
        return links;
    }
    let mut dp = vec![vec![0usize; columns + 1]; rows + 1];
    for row in 1..=rows {
        for column in 1..=columns {
            let left = &left_tokens[left_indices[row - 1]];
            let right = &right_tokens[right_indices[column - 1]];
            dp[row][column] = if token_matches(left, right) {
                dp[row - 1][column - 1] + 1
            } else {
                dp[row - 1][column].max(dp[row][column - 1])
            };
        }
    }
    let mut row = rows;
    let mut column = columns;
    while row > 0 && column > 0 {
        let left = &left_tokens[left_indices[row - 1]];
        let right = &right_tokens[right_indices[column - 1]];
        if token_matches(left, right) {
            links[row - 1] = Some(column - 1);
            row -= 1;
            column -= 1;
        } else if dp[row][column - 1] >= dp[row - 1][column] {
            column -= 1;
        } else {
            row -= 1;
        }
    }
    links
}
