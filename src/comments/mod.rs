pub(crate) mod config;
pub(crate) mod doc;
pub(crate) mod lexer;
pub(crate) mod parser;
pub(crate) mod rules;
pub(crate) mod syntax;

use std::path::Path;

use crate::{
    check,
    error::{AppError, FailureCode},
    file_set,
    git_util::SourceOrigin,
};

use config::CommentConfig;
use lexer::{SourceLine, Span, line_index, source_lines};
use parser::CommentKind;
use rules::{Action, TextEdit};
use syntax::Syntax;

mod report;
#[cfg(test)]
mod tests;

pub(crate) use report::{Finding, Mode, Report, print_report};

#[cfg(test)]
use report::describe;

fn whitespace_or_bom(ch: char) -> bool {
    ch.is_whitespace() || ch == '\u{feff}'
}

fn removal_edit(
    source: &str,
    lines: &[SourceLine],
    block: &parser::CommentBlock,
) -> Option<TextEdit> {
    let token = block.tokens.first()?;
    let first_line = block.lines.first()?;

    if block.close.is_none() {
        let last_line = block.lines.last()?;
        let prefix = &source[first_line.line_start..token.span.start];
        if prefix.chars().all(whitespace_or_bom) {
            return Some(TextEdit {
                span: Span::new(first_line.line_start, last_line.line_end),
                replacement: String::new(),
            });
        }
        let mut start = token.span.start;
        while start > first_line.line_start && matches!(source.as_bytes()[start - 1], b' ' | b'\t')
        {
            start -= 1;
        }
        return Some(TextEdit {
            span: Span::new(start, token.span.end),
            replacement: String::new(),
        });
    }

    let start_line_number = line_index(lines, token.span.start);
    let end_line_number = line_index(lines, token.span.end.saturating_sub(1));
    let start_line = &lines[start_line_number];
    let end_line = &lines[end_line_number];
    let prefix = &source[start_line.start..token.span.start];
    let suffix = &source[token.span.end..end_line.text_end];
    let prefix_is_space = prefix.chars().all(whitespace_or_bom);
    let suffix_is_space = suffix.chars().all(whitespace_or_bom);

    if prefix_is_space && suffix_is_space {
        return Some(TextEdit {
            span: Span::new(start_line.start, end_line.end),
            replacement: String::new(),
        });
    }

    let mut start = token.span.start;
    let mut end = token.span.end;
    if prefix_is_space {
        while end < end_line.text_end && matches!(source.as_bytes()[end], b' ' | b'\t') {
            end += 1;
        }
    } else {
        while start > start_line.start && matches!(source.as_bytes()[start - 1], b' ' | b'\t') {
            start -= 1;
        }
    }

    Some(TextEdit {
        span: Span::new(start, end),
        replacement: String::new(),
    })
}

fn process_source(
    source: &str,
    file: &str,
    syntax: &Syntax,
    config: &CommentConfig,
    mode: Mode,
) -> (Option<String>, Vec<Finding>) {
    let blocks = parser::parse_with_doc(
        source,
        syntax,
        config.plain_doc_for(file),
        &config.directives,
    );
    if blocks.is_empty() {
        return (None, Vec::new());
    }

    let lines = source_lines(source);
    let mut findings = Vec::new();
    let mut edits = Vec::new();

    for block in &blocks {
        let outcome = rules::apply(block, config, syntax.language);
        let keyword = outcome.keyword.as_ref().map(|k| k.canonical.clone());
        let original = outcome.keyword.as_ref().map(|k| k.raw.clone());

        let mut block_findings: Vec<Finding> = outcome
            .actions
            .iter()
            .map(|action| Finding {
                file: file.to_string(),
                line: block.start_line + 1,
                action: action.clone(),
                keyword: keyword.clone(),
                original: original.clone(),
            })
            .collect();

        let removed =
            block.kind == CommentKind::Note && outcome.keyword.is_none() && mode.removes();

        if removed {
            // NOTE: a block that disappears takes all its other problems with
            // it, so only the removal is reported for it.
            block_findings.retain(|finding| finding.action == Action::NoKeyword);
            if let Some(edit) = removal_edit(source, &lines, block) {
                edits.push(edit);
            }
        } else {
            edits.extend(outcome.edits);
        }

        findings.extend(block_findings);
    }

    if edits.is_empty() {
        return (None, findings);
    }

    edits.sort_by_key(|edit| std::cmp::Reverse(edit.span.start));
    let mut output = source.to_string();
    let mut boundary = source.len();
    for edit in edits {
        debug_assert!(
            edit.span.end <= boundary,
            "overlapping comment edits at {}..{} past {boundary}",
            edit.span.start,
            edit.span.end
        );
        output.replace_range(edit.span.start..edit.span.end, &edit.replacement);
        boundary = edit.span.start;
    }

    (Some(output), findings)
}

pub(crate) fn load_config(
    root: &Path,
    app: &crate::common::AppPaths,
) -> Result<CommentConfig, AppError> {
    let global = app.dir().join(config::CONFIG_FILE);
    let project = root.join(config::CONFIG_FILE);
    CommentConfig::load(Some(&global), Some(&project))
}

pub(crate) fn run(
    root: &Path,
    selection: &file_set::Selection,
    mode: Mode,
    app: &crate::common::AppPaths,
) -> Result<Report, AppError> {
    let config = load_config(root, app)?;
    run_with(root, selection, &config, mode)
}

pub(crate) fn hook(root: &Path, app: &crate::common::AppPaths) -> Result<(), AppError> {
    let selection = file_set::collect(root, file_set::Mode::Staged, app)?;
    let report = run(root, &selection, Mode::Report, app)?;
    print_report(&report, Mode::Report);
    if report.failed() {
        return Err(AppError::HookFailed(FailureCode::GENERIC));
    }
    Ok(())
}

fn run_with(
    root: &Path,
    selection: &file_set::Selection,
    config: &CommentConfig,
    mode: Mode,
) -> Result<Report, AppError> {
    let scan_mode = match (selection.origin, mode) {
        (SourceOrigin::Index, Mode::Rewrite | Mode::RewriteRemove) => {
            return Err(AppError::InvalidArgument(
                "--write cannot be used with --staged: it rewrites working tree files".to_string(),
            ));
        }
        (SourceOrigin::Index, Mode::Report | Mode::PreviewRemove) => check::ScanMode::Index,
        (SourceOrigin::Worktree, Mode::Rewrite | Mode::RewriteRemove) => check::ScanMode::Rewrite,
        (SourceOrigin::Worktree, Mode::Report | Mode::PreviewRemove) => check::ScanMode::Worktree,
    };
    let outcome = check::scan_files(
        root,
        &selection.files,
        &selection.ignores,
        scan_mode,
        |file, language, source| {
            let syntax = syntax::syntax_for(language);
            process_source(source, file, &syntax, config, mode)
        },
    )?;

    Ok(Report {
        findings: outcome.findings,
        broken_encoding: outcome.broken_encoding,
        rewritten_files: outcome.rewritten_files,
        keywords: config
            .keywords
            .iter()
            .map(|keyword| keyword.canonical.clone())
            .collect(),
        skipped_repositories: selection.skipped.clone(),
    })
}
