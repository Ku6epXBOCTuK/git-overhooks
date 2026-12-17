pub(crate) mod config;
pub(crate) mod doc;
pub(crate) mod lexer;
pub(crate) mod parser;
pub(crate) mod rules;

use std::path::Path;

use crate::{
    check,
    error::{AppError, FailureCode},
    file_set,
    git_util::SourceOrigin,
};

use config::CommentConfig;
use lexer::{SourceLine, Span, line_index, source_lines};
use parser::{CommentKind, Syntax};
use rules::{Action, TextEdit};

#[derive(Debug)]
pub(crate) struct Finding {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) action: Action,
    pub(crate) keyword: Option<String>,
    pub(crate) original: Option<String>,
}

pub(crate) struct Report {
    pub(crate) findings: Vec<Finding>,
    // NOTE: Files with a known text extension that are not valid UTF-8.
    pub(crate) broken_encoding: Vec<String>,
    pub(crate) rewritten_files: usize,
    pub(crate) keywords: Vec<String>,
    pub(crate) skipped_repositories: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Report,
    PreviewRemove,
    Rewrite,
    RewriteRemove,
}

impl Mode {
    fn rewrites(self) -> bool {
        matches!(self, Self::Rewrite | Self::RewriteRemove)
    }

    fn removes(self) -> bool {
        matches!(self, Self::PreviewRemove | Self::RewriteRemove)
    }
}

impl Report {
    pub(crate) fn failed(&self) -> bool {
        !self.findings.is_empty() || !self.broken_encoding.is_empty()
    }
}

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
            let syntax = parser::syntax_for(language);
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

fn describe(finding: &Finding, expected: &str, mode: Mode) -> String {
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

pub(crate) fn print_report(report: &Report, mode: Mode) {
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
            "[goh] {issues} issue(s) found, nothing changed (run with 'goh comments --write' to apply)"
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments;
    use doc::DocPolicy;

    fn syntax() -> Syntax {
        Syntax {
            language: crate::syntax::Language::JsTs,
            line: &["//"],
            blocks: &[parser::BlockDelimiters::C],
            doc: DocPolicy::jsdoc(),
            strings: lexer::StringStyle::default(),
        }
    }

    fn rust_syntax() -> Syntax {
        parser::syntax_for(crate::syntax::Language::Rust)
    }

    fn selection(
        root: &Path,
        file: &str,
        origin: crate::git_util::SourceOrigin,
    ) -> file_set::Selection {
        file_set::Selection {
            files: vec![file.to_string()],
            origin,
            skipped: Vec::new(),
            ignores: check::goh_ignores(root, &crate::common::test_app("comments")),
        }
    }

    fn run_rust(source: &str, mode: Mode) -> (Option<String>, Vec<Finding>) {
        process_source(
            source,
            "a.rs",
            &rust_syntax(),
            &CommentConfig::default(),
            mode,
        )
    }

    fn run(source: &str) -> (Option<String>, Vec<Finding>) {
        process_source(
            source,
            "a.rs",
            &syntax(),
            &CommentConfig::default(),
            Mode::Report,
        )
    }

    fn run_with_remove(source: &str) -> (Option<String>, Vec<Finding>) {
        process_source(
            source,
            "a.rs",
            &syntax(),
            &CommentConfig::default(),
            Mode::RewriteRemove,
        )
    }

    #[test]
    fn broken_encoding_is_reported_and_fails() {
        let root = std::env::temp_dir().join(format!("goh-comments-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("broken.rs"), b"// \xe2\xe2\xe2\n").unwrap();

        let report = comments::run(
            &root,
            &selection(&root, "broken.rs", crate::git_util::SourceOrigin::Worktree),
            Mode::Report,
            &crate::common::test_app("comments"),
        )
        .unwrap();
        assert_eq!(report.broken_encoding, vec!["broken.rs".to_string()]);
        assert!(report.failed());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn string_content_is_not_treated_as_a_comment() {
        let source = "let a = r#\"\n    // text\n\"#;\n// drop me\n";
        let rust = Syntax {
            language: crate::syntax::Language::Rust,
            strings: lexer::StringStyle::Raw,
            ..syntax()
        };
        let (output, findings) = process_source(
            source,
            "a.rs",
            &rust,
            &CommentConfig::default(),
            Mode::RewriteRemove,
        );
        assert_eq!(output.as_deref(), Some("let a = r#\"\n    // text\n\"#;\n"));
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 4);
    }

    #[test]
    fn removes_and_keeps_surrounding_code() {
        let source = "let a = 1;\n// drop me\nlet z = 0;\n// NOTE: keep\nlet b = 2;\n";
        let (output, findings) = run_with_remove(source);
        assert_eq!(
            output.as_deref(),
            Some("let a = 1;\nlet z = 0;\n// NOTE: keep\nlet b = 2;\n")
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 2);
    }

    #[test]
    fn comment_without_keyword_is_kept_without_remove() {
        let source = "let a = 1;\n// drop me\nlet z = 0;\n";
        let (output, findings) = run(source);
        assert_eq!(output, None);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::NoKeyword);
    }

    #[test]
    fn multiple_blocks_keep_line_numbers() {
        let source = "// drop\nlet a = 1;\n// drop\nlet b = 2;\n// NOTE: keep2\n";
        let (output, findings) = run_with_remove(source);
        assert_eq!(
            output.as_deref(),
            Some("let a = 1;\nlet b = 2;\n// NOTE: keep2\n")
        );
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].line, 1);
        assert_eq!(findings[1].line, 3);
    }

    #[test]
    fn trailing_comment_survives_kept() {
        let source = "let x = 1; // NOTE: keep\n";
        let (output, findings) = run(source);
        assert_eq!(output, None);
        assert!(findings.is_empty());
    }

    #[test]
    fn trailing_comment_removed_keeps_code() {
        let source = "let x = 1; // remove this\nlet y = 2;\n";
        let (output, _) = run_with_remove(source);
        assert_eq!(output.as_deref(), Some("let x = 1;\nlet y = 2;\n"));
    }

    #[test]
    fn non_ascii_is_reported_not_rewritten() {
        let source = "// NOTE: русский текст\n";
        let (output, findings) = run(source);
        assert_eq!(output, None);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::NonAscii);
    }

    #[test]
    fn non_ascii_message_omits_keyword_when_absent() {
        let finding = |keyword| Finding {
            file: "a.rs".to_string(),
            line: 1,
            action: Action::NonAscii,
            keyword,
            original: None,
        };
        assert_eq!(
            describe(&finding(Some("NOTE".to_string())), "NOTE:", Mode::Report),
            "non-ascii characters in comment (keyword NOTE)"
        );
        assert_eq!(
            describe(&finding(None), "NOTE:", Mode::Report),
            "non-ascii characters in comment"
        );
    }

    #[test]
    fn doc_comment_does_not_swallow_file() {
        let source = "/// doc\npub fn b() {}\n\n// NOTE: one\n// two\n// three\n// four\n";
        let (output, findings) = run(source);
        assert_eq!(
            output.as_deref(),
            Some("/// doc\npub fn b() {}\n\n// NOTE: [cut] one\n// two\n// three\n")
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::Truncated { lines: 4, max: 3 });
        assert_eq!(findings[0].line, 4);
    }

    #[test]
    fn clean_file_untouched() {
        let source = "fn main() {}\n";
        let (output, findings) = run(source);
        assert_eq!(output, None);
        assert!(findings.is_empty());
    }

    #[test]
    fn one_block_reports_every_problem() {
        let source = "// plain text\n// second\n// third\n// fourth\n";
        let (output, findings) = run(source);
        assert_eq!(
            output.as_deref(),
            Some("// plain [cut] text\n// second\n// third\n")
        );
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].action, Action::NoKeyword);
        assert_eq!(findings[1].action, Action::Truncated { lines: 4, max: 3 });
        assert_eq!(findings[0].line, 1);
        assert_eq!(findings[1].line, 1);
    }

    #[test]
    fn removed_block_reports_only_the_removal() {
        let source = "// plain text\n// second\n// third\n// fourth\n";
        let (output, findings) = run_with_remove(source);
        assert!(output.is_some());
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::NoKeyword);
    }

    #[test]
    fn normalized_keyword_is_named_in_report() {
        let source = "/** to-do: fix */\nlet x = 1;\n";
        let (output, findings) = run(source);
        assert_eq!(output.as_deref(), Some("/** TODO: fix */\nlet x = 1;\n"));
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].keyword.as_deref(), Some("TODO"));
        assert_eq!(findings[0].original.as_deref(), Some("to-do"));
    }

    #[test]
    fn no_trailing_newline_preserved() {
        let source = "// drop\nlet x = 1;";
        let (output, _) = run_with_remove(source);
        assert_eq!(output.as_deref(), Some("let x = 1;"));
    }

    // NOTE: staged-mode tests talk to the git index, so a temporary repo is
    // created and cleaned up inside the test.

    #[test]
    fn reads_staged_content_not_worktree() {
        use std::process::Command;

        let app_dir = std::env::temp_dir().join(format!("goh-test-app-{}", std::process::id()));
        let root = std::env::temp_dir().join(format!("goh-staged-{}", std::process::id()));
        if root.exists() {
            let _ = std::fs::remove_dir_all(&root);
        }
        if app_dir.exists() {
            let _ = std::fs::remove_dir_all(&app_dir);
        }
        std::fs::create_dir_all(&root).unwrap();
        let app = crate::common::AppPaths::new(app_dir);

        Command::new("git")
            .args(["init", "-q", &root.to_string_lossy()])
            .status()
            .unwrap();
        Command::new("git")
            .args(["config", "user.email", "test@example.com"])
            .current_dir(&root)
            .status()
            .unwrap();
        Command::new("git")
            .args(["config", "user.name", "Test"])
            .current_dir(&root)
            .status()
            .unwrap();

        let file = root.join("foo.rs");
        // NOTE: Worktree: NOTE (will be overridden by the staged content).
        std::fs::write(&file, "// NOTE: keep\nfn main() {}\n").unwrap();

        // NOTE: Stage a comment without a keyword; then change the worktree without
        // staging, so the worktree only has a NOTE.
        std::fs::write(&file, "// just a comment\nfn main() {}\n").unwrap();
        Command::new("git")
            .args(["add", "foo.rs"])
            .current_dir(&root)
            .status()
            .unwrap();
        std::fs::write(&file, "// NOTE: keep\nfn main() {}\n").unwrap();

        // NOTE: Worktree now has a NOTE (unstaged), index has a comment without a keyword (staged).
        let staged =
            crate::git_util::read_staged_bytes(&root, "foo.rs").expect("read staged content");
        let staged = String::from_utf8(staged).expect("staged content is valid UTF-8");
        assert!(staged.contains("// just a comment"));
        assert!(!staged.contains("// NOTE: keep"));

        // NOTE: run() with Mode::Report must report the staged comment, not the
        // worktree NOTE. The NOTE comment is not even listed, and the staged
        // "just a comment" would be reported as removed.
        let report = comments::run(
            &root,
            &selection(&root, "foo.rs", crate::git_util::SourceOrigin::Index),
            Mode::Report,
            &app,
        )
        .unwrap();
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].action, Action::NoKeyword);
        assert!(report.findings[0].keyword.is_none());
    }

    fn finding(action: Action, keyword: Option<&str>, original: Option<&str>) -> Finding {
        Finding {
            file: "a.rs".to_string(),
            line: 1,
            action,
            keyword: keyword.map(str::to_string),
            original: original.map(str::to_string),
        }
    }

    #[test]
    fn normalized_message_keeps_the_original_spelling() {
        let message = describe(
            &finding(Action::Normalized, Some("TODO"), Some("todo")),
            "NOTE:, TODO: or FIXME:",
            Mode::Report,
        );
        assert!(message.contains("'todo'"), "{message}");
        assert!(message.contains("'TODO'"), "{message}");
    }

    fn doc_config() -> CommentConfig {
        CommentConfig {
            doc_paths: vec!["src/components/**".to_string()],
            ..CommentConfig::default()
        }
    }

    const PROP_DOC: &str =
        "interface Props {\n  /** Text on the button. */\n  label?: string;\n}\n";

    #[test]
    fn plain_jsdoc_in_doc_path_is_not_reported() {
        let (output, findings) = process_source(
            PROP_DOC,
            "src/components/Button.svelte",
            &syntax(),
            &doc_config(),
            Mode::Report,
        );
        assert_eq!(output, None);
        assert!(findings.is_empty());
    }

    #[test]
    fn plain_jsdoc_outside_doc_path_is_reported() {
        let (_, findings) = process_source(
            PROP_DOC,
            "src/App.svelte",
            &syntax(),
            &doc_config(),
            Mode::Report,
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::NoKeyword);
    }

    #[test]
    fn doc_comment_is_not_removed_by_remove() {
        let (output, findings) = process_source(
            PROP_DOC,
            "src/components/Button.svelte",
            &syntax(),
            &doc_config(),
            Mode::RewriteRemove,
        );
        assert_eq!(output, None);
        assert!(findings.is_empty());
    }

    #[test]
    fn description_tag_is_documentation() {
        let (output, findings) = run("/** @description Text. */\nlet x = 1;\n");
        assert_eq!(output, None);
        assert!(findings.is_empty());
    }

    #[test]
    fn detached_description_tag_outside_doc_paths_is_reported() {
        let (output, findings) = process_source(
            "/** @description Text. */\n\nlet x = 1;\n",
            "src/App.ts",
            &syntax(),
            &CommentConfig::default(),
            Mode::Report,
        );
        assert_eq!(output, None);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::NoKeyword);
        assert_eq!(findings[0].line, 1);
    }

    #[test]
    fn safety_keyword_is_scoped_to_rust() {
        let source = "// SAFETY: pointer is valid\nunsafe {}\n";
        let (output, findings) = run_rust(source, Mode::Report);
        assert_eq!(output, None);
        assert!(findings.is_empty());

        let (_, findings) = run(source);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::NoKeyword);
    }

    #[test]
    fn rust_doc_non_ascii_is_reported_not_rewritten() {
        let source = "/// # Примеры\n/// text\npub fn f() {}\n";
        let (output, findings) = run_rust(source, Mode::Report);
        assert_eq!(output, None);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::DocNonAscii);
        assert_eq!(findings[0].line, 1);
    }

    #[test]
    fn rust_doc_is_not_removed() {
        let source = "/// # Examples\n/// text\npub fn f() {}\n";
        let (output, findings) = run_rust(source, Mode::RewriteRemove);
        assert_eq!(output, None);
        assert!(findings.is_empty());
    }

    #[test]
    fn rust_doc_ascii_is_clean() {
        let source =
            "/// Returns `value`.\n///\n/// # Examples\n///\n/// let x = 1;\npub fn f() {}\n";
        let (output, findings) = run_rust(source, Mode::Report);
        assert_eq!(output, None);
        assert!(findings.is_empty());
    }

    #[test]
    fn plain_rust_doc_is_a_normal_comment() {
        let source = "/// just a note\nfn f() {}\n";
        let (output, findings) = run_rust(source, Mode::Report);
        assert_eq!(output, None);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::NoKeyword);

        let (output, _) = run_rust(source, Mode::RewriteRemove);
        assert_eq!(output.as_deref(), Some("fn f() {}\n"));
    }

    #[test]
    fn rust_doc_above_private_item_is_a_normal_comment() {
        let source = "/// # Examples\n/// text\nfn f() {}\n";
        let (output, findings) = run_rust(source, Mode::Report);
        assert_eq!(output, None);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::NoKeyword);

        let (output, _) = run_rust(source, Mode::RewriteRemove);
        assert_eq!(output.as_deref(), Some("fn f() {}\n"));
    }

    #[test]
    fn rust_doc_above_private_item_reports_plain_non_ascii() {
        let source = "/// # Примеры\n/// text\nfn f() {}\n";
        let (_, findings) = run_rust(source, Mode::Report);
        assert_eq!(findings.len(), 2);
        assert!(
            findings
                .iter()
                .any(|finding| finding.action == Action::NonAscii)
        );
        assert!(
            findings
                .iter()
                .any(|finding| finding.action == Action::NoKeyword)
        );
    }

    #[test]
    fn detached_rust_doc_is_a_normal_comment() {
        let source = "/// # Examples\n/// text\n\npub fn f() {}\n";
        let (_, findings) = run_rust(source, Mode::Report);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].action, Action::NoKeyword);
    }

    #[test]
    fn jsdoc_linkplain_is_documentation() {
        let source = "/** See {@linkplain Foo}. */\nexport function f() {}\n";
        let (output, findings) = process_source(
            source,
            "src/App.ts",
            &syntax(),
            &CommentConfig::default(),
            Mode::Report,
        );
        assert_eq!(output, None);
        assert!(findings.is_empty());
    }

    #[test]
    fn comment_after_block_close_is_reported() {
        let source = "/* eslint-disable */ // plain note\n";
        let (_, findings) = run(source);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 1);
        assert_eq!(findings[0].action, Action::NoKeyword);
    }

    #[test]
    fn comment_on_block_close_line_is_reported() {
        let source = "/* eslint-disable\n*/ // plain note\n";
        let (_, findings) = run(source);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 2);
    }

    #[test]
    fn comment_after_triple_quote_close_is_reported() {
        let syntax = parser::syntax_for(crate::syntax::Language::Python);
        let source = "x = \"\"\"\ntext\n\"\"\" # plain note\n";
        let (_, findings) = process_source(
            source,
            "a.py",
            &syntax,
            &CommentConfig::default(),
            Mode::Report,
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 3);
    }

    #[test]
    fn comment_after_yaml_block_scalar_dedent_is_reported() {
        let syntax = parser::syntax_for(crate::syntax::Language::Yaml);
        let source = "key: |\n  text\nnext: 1 # plain note\n";
        let (_, findings) = process_source(
            source,
            "a.yaml",
            &syntax,
            &CommentConfig::default(),
            Mode::Report,
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 3);
    }

    #[test]
    fn rewrite_preserves_crlf_line_endings() {
        let source = "// to-do: x\r\nlet y = 2;\r\n";
        let (output, _) = run(source);
        assert_eq!(output.as_deref(), Some("// TODO: x\r\nlet y = 2;\r\n"));

        let source = "// drop\r\nlet a = 1;\r\n";
        let (output, _) = run_with_remove(source);
        assert_eq!(output.as_deref(), Some("let a = 1;\r\n"));
    }

    #[test]
    fn write_mode_rewrites_worktree_files() {
        let root = std::env::temp_dir().join(format!("goh-comments-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.rs");
        std::fs::write(&file, "// NOTE: one\n// two\n// three\n// four\n").unwrap();

        let report = comments::run(
            &root,
            &selection(&root, "a.rs", crate::git_util::SourceOrigin::Worktree),
            Mode::Rewrite,
            &crate::common::test_app("comments"),
        )
        .unwrap();
        assert_eq!(report.rewritten_files, 1);
        assert_eq!(report.findings.len(), 1);
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(written.contains("// NOTE: [cut] one"), "{written}");

        let _ = std::fs::remove_dir_all(&root);
    }
}
