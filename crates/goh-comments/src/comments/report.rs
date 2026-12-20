use super::rules::Action;

#[derive(Debug)]
pub(crate) struct Finding {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) action: Action,
    pub(crate) keyword: Option<String>,
    pub(crate) original: Option<String>,
}

#[derive(Debug)]
pub struct Report {
    pub(crate) findings: Vec<Finding>,
    // NOTE: Files with a known text extension that are not valid UTF-8.
    pub(crate) broken_encoding: Vec<String>,
    pub(crate) rewritten_files: usize,
    pub(crate) keywords: Vec<String>,
    pub(crate) skipped_repositories: Vec<String>,
    pub(crate) mode: Mode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Report,
    PreviewRemove,
    Rewrite,
    RewriteRemove,
}

impl Mode {
    pub(crate) fn rewrites(self) -> bool {
        matches!(self, Self::Rewrite | Self::RewriteRemove)
    }

    pub(crate) fn removes(self) -> bool {
        matches!(self, Self::PreviewRemove | Self::RewriteRemove)
    }
}

impl Report {
    #[must_use]
    pub fn failed(&self) -> bool {
        !self.findings.is_empty() || !self.broken_encoding.is_empty()
    }
}

fn expected_keywords(keywords: &[String]) -> String {
    let list: Vec<String> = keywords
        .iter()
        .map(|keyword| format!("{keyword}:"))
        .collect();

    match list.len() {
        0 => "a keyword".to_string(),
        1 => list[0].clone(),
        _ => format!(
            "{} or {}",
            list[..list.len() - 1].join(", "),
            list[list.len() - 1]
        ),
    }
}

pub(super) fn describe(finding: &Finding, expected: &str, mode: Mode) -> String {
    match &finding.action {
        Action::NoKeyword => {
            let outcome = match mode {
                Mode::RewriteRemove => "the whole block was removed",
                Mode::PreviewRemove => "the whole block would be removed",
                Mode::Report | Mode::Rewrite => "the block is kept, removal needs --remove",
            };
            format!(
                "no keyword at the start of the comment: expected {expected} - {outcome}; docs need a signal: `name`, # Heading, code, link or @tag"
            )
        }
        Action::Normalized => {
            let original = finding.original.as_deref().unwrap_or_default();
            let canonical = finding.keyword.as_deref().unwrap_or_default();
            format!("keyword normalized: '{original}' -> '{canonical}'")
        }
        Action::Truncated { lines, max } => {
            let outcome = if mode.rewrites() {
                format!("cut to {max} lines")
            } else {
                format!("will be cut to {max} lines")
            };
            format!(
                "comment too long: {lines} lines > max_lines = {max} - {outcome} (marker [cut])"
            )
        }
        Action::NonAscii => match finding.keyword.as_deref() {
            Some(keyword) => format!("non-ascii characters in comment (keyword {keyword})"),
            None => "non-ascii characters in comment".to_string(),
        },
        Action::DocNonAscii => {
            "non-ascii characters in rust doc: documentation must be in English".to_string()
        }
    }
}

pub fn print_report(report: &Report) {
    let mode = report.mode;
    let issues = report.findings.len() + report.broken_encoding.len();

    if issues == 0 {
        println!("[goh] comments: ok");
        print_skipped(report);
        return;
    }

    let expected = expected_keywords(&report.keywords);
    let write = mode.rewrites();

    for finding in &report.findings {
        let message = describe(finding, &expected, mode);
        println!("[goh] {}:{}: {message}", finding.file, finding.line);
    }

    for file in &report.broken_encoding {
        println!("[goh] {file}: not valid UTF-8, skipped (broken encoding? re-save as UTF-8)");
    }

    if !write {
        println!(
            "[goh] {issues} issue(s) found, nothing changed (run with 'goh-comments --write' to apply)"
        );
        print_skipped(report);
        return;
    }

    if report.rewritten_files > 0 {
        println!(
            "[goh] {} file(s) rewritten in the working tree. Nothing was staged: review with git diff, stage and commit again.",
            report.rewritten_files
        );
    }

    println!("[goh] Commit aborted: nothing was staged, review with git diff.");
    print_skipped(report);
}

fn print_skipped(report: &Report) {
    for repository in &report.skipped_repositories {
        println!("[goh] skipped nested repository: {repository}");
    }
}
