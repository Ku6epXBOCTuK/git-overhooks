mod lines;
mod rust;
mod script;

use std::ops::Range;
use std::path::Path;

pub(crate) use lines::{CellKind, FileSyntax, LineRules, SyntaxLine};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Script,
}

impl Language {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "rs" => Some(Self::Rust),
            "js" | "jsx" | "ts" | "tsx" | "mts" | "cts" | "mjs" | "cjs" => Some(Self::Script),
            _ => None,
        }
    }

    fn parse(self, source: &str, file: &str) -> Option<SyntaxModel> {
        match self {
            Self::Rust => rust::parse(source),
            Self::Script => script::parse(source, file),
        }
    }

    pub(crate) fn line_rules(self) -> LineRules {
        match self {
            Self::Rust => LineRules::Rust,
            Self::Script => LineRules::Script,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum SourceAnalysis {
    Parsed {
        old: SyntaxModel,
        new: SyntaxModel,
    },
    Lines {
        rules: LineRules,
        old: FileSyntax,
        new: FileSyntax,
    },
}

impl SourceAnalysis {
    pub(crate) fn parse(old: &str, new: &str, file: &str, rules: LineRules) -> Self {
        let language = match rules {
            LineRules::Rust => Some(Language::Rust),
            LineRules::Script => Some(Language::Script),
            LineRules::Markup => None,
        };
        if let Some(language) = language
            && let Some(old_model) = language.parse(old, file)
            && let Some(new_model) = language.parse(new, file)
        {
            return Self::Parsed {
                old: old_model,
                new: new_model,
            };
        }
        Self::Lines {
            rules,
            old: FileSyntax::parse(old, rules),
            new: FileSyntax::parse(new, rules),
        }
    }
}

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
    MacroBody,
}

impl RegionKind {
    fn is_unconditional(self) -> bool {
        matches!(
            self,
            Self::Declaration | Self::Import | Self::Attribute | Self::MemberAccess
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

    fn macro_spans(&self) -> impl Iterator<Item = &Range<usize>> {
        self.regions
            .iter()
            .filter(|region| region.kind == RegionKind::MacroBody)
            .map(|region| &region.span)
    }

    fn tokens_in(&self, range: &Range<usize>) -> Vec<usize> {
        self.tokens
            .iter()
            .enumerate()
            .filter(|(_, token)| intersects(&token.span, range))
            .map(|(index, _)| index)
            .collect()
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

pub fn classify(
    old_start: usize,
    new_start: usize,
    removed: &[String],
    added: &[String],
    old: &SyntaxModel,
    new: &SyntaxModel,
) -> (Vec<bool>, Vec<bool>) {
    let old_context = old.context(old_start, removed.len());
    let new_context = new.context(new_start, added.len());
    let old_tokens = old.tokens_in(&old_context);
    let new_tokens = new.tokens_in(&new_context);
    let old_links = lcs_matches(&old.tokens, &old_tokens, &new.tokens, &new_tokens);
    let new_links = lcs_matches(&new.tokens, &new_tokens, &old.tokens, &old_tokens);
    if old_links.iter().all(Option::is_some) && new_links.iter().all(Option::is_some) {
        return (vec![true; removed.len()], vec![true; added.len()]);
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
    let macro_dirty = rejected_in_macro(old, &old_tokens, &old_accepted)
        || rejected_in_macro(new, &new_tokens, &new_accepted);
    let old_macro = macro_lines(removed, old_start, old);
    let new_macro = macro_lines(added, new_start, new);
    let mut old_decision = initial_decisions(&old_direct, &old_macro, macro_dirty);
    let mut new_decision = initial_decisions(&new_direct, &new_macro, macro_dirty);
    let old_token_lines = token_lines(removed.len(), old_start, old, &old_tokens);
    let new_token_lines = token_lines(added.len(), new_start, new, &new_tokens);
    propagate_lines(
        &mut old_decision,
        &mut new_decision,
        &old_token_lines,
        &new_token_lines,
        &old_links,
        &new_links,
    );
    (old_decision, new_decision)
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

fn rejected_in_macro(
    model: &SyntaxModel,
    hunk_tokens: &[usize],
    accepted: &[Option<bool>],
) -> bool {
    hunk_tokens.iter().enumerate().any(|(position, index)| {
        accepted[position] == Some(false)
            && model
                .macro_spans()
                .any(|span| contains(span, &model.tokens[*index].span))
    })
}

fn macro_lines(lines: &[String], start: usize, model: &SyntaxModel) -> Vec<bool> {
    lines
        .iter()
        .enumerate()
        .map(|(offset, text)| {
            if text.trim().is_empty() {
                return false;
            }
            let line_span = model.context(start + offset, 1);
            model.macro_spans().any(|span| intersects(span, &line_span))
        })
        .collect()
}

fn initial_decisions(
    direct: &[Option<bool>],
    macro_lines: &[bool],
    macro_dirty: bool,
) -> Vec<bool> {
    direct
        .iter()
        .zip(macro_lines)
        .map(|(decision, inside_macro)| {
            if macro_dirty && *inside_macro {
                false
            } else {
                decision.unwrap_or(true)
            }
        })
        .collect()
}

fn token_lines(
    line_count: usize,
    start: usize,
    model: &SyntaxModel,
    hunk_tokens: &[usize],
) -> Vec<Vec<usize>> {
    let spans: Vec<Range<usize>> = (0..line_count)
        .map(|offset| model.context(start + offset, 1))
        .collect();
    hunk_tokens
        .iter()
        .map(|index| {
            let token = &model.tokens[*index];
            spans
                .iter()
                .enumerate()
                .filter(|(_, span)| intersects(&token.span, span))
                .map(|(offset, _)| offset)
                .collect()
        })
        .collect()
}

fn propagate_lines(
    old: &mut [bool],
    new: &mut [bool],
    old_lines: &[Vec<usize>],
    new_lines: &[Vec<usize>],
    old_links: &[Option<usize>],
    new_links: &[Option<usize>],
) {
    loop {
        let mut changed = false;
        for (position, link) in old_links.iter().enumerate() {
            let Some(new_position) = *link else {
                continue;
            };
            if old_lines[position].iter().any(|offset| !old[*offset]) {
                for &offset in &new_lines[new_position] {
                    if new[offset] {
                        new[offset] = false;
                        changed = true;
                    }
                }
            }
        }
        for (position, link) in new_links.iter().enumerate() {
            let Some(old_position) = *link else {
                continue;
            };
            if new_lines[position].iter().any(|offset| !new[*offset]) {
                for &offset in &old_lines[old_position] {
                    if old[offset] {
                        old[offset] = false;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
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
