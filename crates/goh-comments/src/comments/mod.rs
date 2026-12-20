pub(crate) mod config;
pub(crate) mod doc;
pub(crate) mod lexer;
pub(crate) mod parser;
pub(crate) mod rules;
pub(crate) mod syntax;

use std::path::Path;

use goh_core::{
    AppPaths, Error,
    file_set::{SelectedFiles, Selection},
    scan,
};

use config::CommentConfig;
use lexer::{SourceLine, Span, line_index, source_lines};
use parser::CommentKind;
use rules::{Action, TextEdit};
use syntax::Syntax;

mod report;
#[cfg(test)]
mod tests;

pub use config::DEFAULT_CONFIG;
pub(crate) use report::{Finding, Mode};
pub use report::{Report, print_report};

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

fn load_config(root: &Path, app: &AppPaths) -> Result<CommentConfig, Error> {
    let global = app.dir().join(goh_core::CONFIG_FILE);
    let project = root.join(goh_core::CONFIG_FILE);
    CommentConfig::load(Some(&global), Some(&project))
}

fn keywords(config: &CommentConfig) -> Vec<String> {
    config
        .keywords
        .iter()
        .map(|keyword| keyword.canonical.clone())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Remove {
    Keep,
    Remove,
}

/// # Errors
/// Returns [`Error`] when a selected file cannot be read, parsed or git fails.
pub fn check(
    root: &Path,
    selection: &Selection,
    remove: Remove,
    app: &AppPaths,
) -> Result<Report, Error> {
    let config = load_config(root, app)?;
    let mode = if remove == Remove::Remove {
        Mode::PreviewRemove
    } else {
        Mode::Report
    };
    let files = selection.files();
    let outcome = scan::read_files(
        root,
        &files.files,
        &files.ignores,
        selection.origin(),
        |file, language, source| {
            let syntax = syntax::syntax_for(language);
            process_source(source, file, &syntax, &config, mode).1
        },
    )?;

    Ok(Report {
        findings: outcome.findings,
        broken_encoding: outcome.broken_encoding,
        rewritten_files: 0,
        keywords: keywords(&config),
        skipped_repositories: files.skipped.clone(),
        mode,
    })
}

/// # Errors
/// Returns [`Error`] when a selected file cannot be read, parsed, written or git fails.
pub fn rewrite(
    root: &Path,
    files: &SelectedFiles,
    remove: Remove,
    app: &AppPaths,
) -> Result<Report, Error> {
    let config = load_config(root, app)?;
    let mode = if remove == Remove::Remove {
        Mode::RewriteRemove
    } else {
        Mode::Rewrite
    };
    let outcome = scan::rewrite_files(
        root,
        &files.files,
        &files.ignores,
        |file, language, source| {
            let syntax = syntax::syntax_for(language);
            process_source(source, file, &syntax, &config, mode)
        },
    )?;

    Ok(Report {
        findings: outcome.findings,
        broken_encoding: outcome.broken_encoding,
        rewritten_files: outcome.rewritten_files,
        keywords: keywords(&config),
        skipped_repositories: files.skipped.clone(),
        mode,
    })
}

#[must_use]
pub fn help() -> String {
    let extensions = syntax::extension_groups()
        .into_iter()
        .map(|(marker, extensions)| format_extension_row(marker, &extensions))
        .collect::<String>();
    include_str!("../comments_help.txt")
        .replace("{{checked-extensions}}", &extensions)
        .replace("{{comments-script}}", crate::SCRIPT_NAME)
}

fn format_extension_row(marker: &str, extensions: &[&str]) -> String {
    let prefix = format!("     {marker:<4}");
    let indent = " ".repeat(prefix.len());
    let mut output = String::new();
    let mut line = prefix;
    let mut has_extension = false;

    for extension in extensions {
        if has_extension && line.len() + extension.len() > 92 {
            output.push_str(line.trim_end());
            output.push('\n');
            line.clone_from(&indent);
        }

        line.push_str(extension);
        line.push(' ');
        has_extension = true;
    }

    output.push_str(line.trim_end());
    output.push('\n');
    output
}
