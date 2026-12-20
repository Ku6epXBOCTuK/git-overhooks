use std::path::Path;

use goh_core::{
    Error, Language,
    file_set::{SelectedFiles, Selection},
    scan,
};

mod layout;
mod lines;
mod outline;
mod rust;
mod script;

pub use layout::Spacing;

pub const NAME: &str = "blank";
pub const SCRIPT_NAME: &str = "00-format.sh";
pub const HOOK_NAME: &str = "pre-commit";
pub const DESCRIPTION: &str = "Blank line formatter for code blocks";
pub const LONG_ABOUT: &str =
    "Normalize blank lines between statements and items in Rust and JS/TS files.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Mode {
    #[default]
    Check,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct SpacingChange {
    pub line: usize,
    pub expected: Spacing,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct FormatResult {
    pub output: String,
    pub changes: Vec<SpacingChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FormatError {
    Parse(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Finding {
    pub file: String,
    pub line: usize,
    pub expected: Spacing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParseFailure {
    pub file: String,
    pub message: String,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct Report {
    mode: Mode,
    findings: Vec<Finding>,
    parse_failures: Vec<ParseFailure>,
    broken_encoding: Vec<String>,
    rewritten_files: Vec<String>,
    skipped_repositories: Vec<String>,
}

impl Report {
    #[must_use]
    pub fn failed(&self) -> bool {
        !self.findings.is_empty()
            || !self.parse_failures.is_empty()
            || !self.broken_encoding.is_empty()
    }

    #[must_use]
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }

    #[must_use]
    pub fn parse_failures(&self) -> &[ParseFailure] {
        &self.parse_failures
    }
}

enum FileIssue {
    Finding(Finding),
    Parse(ParseFailure),
}

fn supported(language: Language) -> bool {
    matches!(language, Language::Rust | Language::JsTs)
}

fn newline(source: &str) -> &'static str {
    let bytes = source.as_bytes();

    match bytes.iter().position(|byte| *byte == b'\n') {
        Some(index) if index > 0 && bytes[index - 1] == b'\r' => "\r\n",
        _ => "\n",
    }
}

fn format_body(
    language: Language,
    source: &str,
    lines: &lines::LineIndex<'_>,
) -> Result<layout::Formatted, FormatError> {
    let lists = match language {
        Language::Rust => rust::extract(source, lines),
        Language::JsTs => script::extract(source, lines),
        _ => return Err(FormatError::Parse("unsupported language".to_string())),
    }
    .map_err(FormatError::Parse)?;
    let comments = if language == Language::Rust {
        layout::CommentNesting::Nested
    } else {
        layout::CommentNesting::Flat
    };
    Ok(layout::format(
        &lists,
        source,
        lines,
        newline(source),
        comments,
    ))
}

fn format_with_bom(language: Language, source: &str) -> Result<FormatResult, FormatError> {
    let (bom, body) = source
        .strip_prefix('\u{feff}')
        .map_or(("", source), |rest| ("\u{feff}", rest));
    let lines = lines::LineIndex::new(body);
    let formatted = format_body(language, body, &lines)?;
    let changes = formatted
        .changes
        .into_iter()
        .map(|change| SpacingChange {
            line: change.line,
            expected: change.expected,
        })
        .collect();
    let output = if bom.is_empty() {
        formatted.output
    } else {
        format!("{bom}{}", formatted.output)
    };
    Ok(FormatResult { output, changes })
}

/// # Errors
/// Returns [`FormatError`] when the source does not parse as the selected language.
pub fn format_source(language: Language, source: &str) -> Result<FormatResult, FormatError> {
    if !supported(language) {
        return Err(FormatError::Parse("unsupported language".to_string()));
    }

    format_with_bom(language, source)
}

fn spacing_findings(file: &str, result: &FormatResult, original: &str) -> Vec<FileIssue> {
    if result.output == original {
        return Vec::new();
    }

    let changes = if result.changes.is_empty() {
        vec![SpacingChange {
            line: 1,
            expected: Spacing::Blank,
        }]
    } else {
        result.changes.clone()
    };
    changes
        .into_iter()
        .map(|change| {
            FileIssue::Finding(Finding {
                file: file.to_string(),
                line: change.line,
                expected: change.expected,
            })
        })
        .collect()
}

/// # Errors
/// Returns [`Error`] when selected files cannot be read or git fails.
pub fn check(root: &Path, selection: &Selection) -> Result<Report, Error> {
    let files = selection.files();
    let outcome = scan::read_files(
        root,
        &files.files,
        &files.ignores,
        selection.origin(),
        |file, language, source| {
            if !supported(language) {
                return Vec::new();
            }

            match format_source(language, source) {
                Ok(result) => spacing_findings(file, &result, source),
                Err(FormatError::Parse(message)) => vec![FileIssue::Parse(ParseFailure {
                    file: file.to_string(),
                    message,
                })],
            }
        },
    )?;

    let mut findings = Vec::new();
    let mut parse_failures = Vec::new();

    for issue in outcome.findings {
        match issue {
            FileIssue::Finding(finding) => findings.push(finding),
            FileIssue::Parse(failure) => parse_failures.push(failure),
        }
    }

    Ok(Report {
        mode: Mode::Check,
        findings,
        parse_failures,
        broken_encoding: outcome.broken_encoding,
        rewritten_files: Vec::new(),
        skipped_repositories: files.skipped.clone(),
    })
}

/// # Errors
/// Returns [`Error`] when selected files cannot be read, rewritten or git fails.
pub fn rewrite(root: &Path, files: &SelectedFiles) -> Result<Report, Error> {
    let outcome = scan::rewrite_files(
        root,
        &files.files,
        &files.ignores,
        |file, language, source| {
            if !supported(language) {
                return (None, Vec::new());
            }

            match format_source(language, source) {
                Ok(result) => {
                    if result.output == source {
                        (None, Vec::new())
                    } else {
                        (Some(result.output), Vec::new())
                    }
                }
                Err(FormatError::Parse(message)) => (
                    None,
                    vec![FileIssue::Parse(ParseFailure {
                        file: file.to_string(),
                        message,
                    })],
                ),
            }
        },
    )?;

    let mut parse_failures = Vec::new();

    for issue in outcome.findings {
        if let FileIssue::Parse(failure) = issue {
            parse_failures.push(failure);
        }
    }

    let rewritten_files = (0..outcome.rewritten_files)
        .map(|index| format!("file {}", index + 1))
        .collect();

    Ok(Report {
        mode: Mode::Write,
        findings: Vec::new(),
        parse_failures,
        broken_encoding: outcome.broken_encoding,
        rewritten_files,
        skipped_repositories: files.skipped.clone(),
    })
}

fn describe_spacing(expected: Spacing) -> &'static str {
    match expected {
        Spacing::Tight => "expected no blank line",
        Spacing::Blank => "expected a blank line",
        Spacing::Preserve => "expected preserved grouping",
    }
}

pub fn print_report(report: &Report) {
    let issues = report.findings.len() + report.parse_failures.len() + report.broken_encoding.len();

    if issues > 0 {
        for finding in &report.findings {
            println!(
                "[goh] {}:{}: {}",
                finding.file,
                finding.line,
                describe_spacing(finding.expected)
            );
        }

        for failure in &report.parse_failures {
            println!("[goh] {}: parse failed: {}", failure.file, failure.message);
        }

        for file in &report.broken_encoding {
            println!("[goh] {file}: not valid UTF-8, skipped (broken encoding? re-save as UTF-8)");
        }

        println!("[goh] {issues} issue(s) found");
    } else if report.mode == Mode::Write && !report.rewritten_files.is_empty() {
        println!(
            "[goh] blank: rewrote {} file(s)",
            report.rewritten_files.len()
        );
    } else {
        println!("[goh] blank: ok");
    }

    for repository in &report.skipped_repositories {
        println!("[goh] skipped nested repository: {repository}");
    }
}

#[must_use]
pub fn help() -> String {
    let mut rust_extensions = Vec::new();
    let mut js_extensions = Vec::new();

    for (language, extension) in Language::extensions() {
        match language {
            Language::Rust => rust_extensions.push(extension),
            Language::JsTs => js_extensions.push(extension),
            _ => {}
        }
    }

    let rust = rust_extensions.join(" ");
    let js = js_extensions.join(" ");

    format!(
        r"WHY
  Blank lines between code blocks are part of the code style. This tool
  normalizes them from syntax and checks the result.

CHECKED FILES
  default:   staged, modified and untracked files
  --staged:  staged files only, the content is read from the git index
  --all:     every file in the repository except ignored ones
  A file is checked when its extension is one of:
    .rs: {rust}
    JS/TS: {js}
  Other files are not checked. Binary files are skipped silently. A checked
  file that is not valid UTF-8 is a finding: broken encoding. A file that
  does not parse is a finding and is never rewritten.

MODES
  --check (default): report spacing differences, exit 1 when there are issues
  --write: rewrite files in the working tree, exit 0 when writes succeed
  --staged conflicts with --write.

RULES
  Rust module: use and extern crate items, bodyless mod declarations and
  const/static items keep existing blank-line grouping; every other item is a
  separate paragraph. impl and trait members are separate paragraphs.

  Rust blocks: let statements and simple expressions (including return, break,
  continue and yield) keep existing blank-line grouping among themselves; each
  control-flow construct (if, match, for, while, loop, unsafe, async, block and
  const block) is its own paragraph; nested items are isolated.

  JS/TS: imports and variable declarations, and simple statements (expression,
  return, throw, break and continue) keep existing blank-line grouping among
  themselves; class properties keep existing blank-line grouping; control-flow
  statements and function, class, interface, type and enum declarations are
  isolated. Class methods are isolated.

  In a soft group, no blank line stays tight; one or more blank lines collapse
  to one. Hard boundaries force one blank line. Extra blank lines collapse to
  one. No blank line directly after {{ or before }}. Comments on the same line
  stay with the previous statement. A comment block directly above a statement
  belongs to that statement. A comment block separated by a blank line is a
  section boundary with one blank line around it. Doc comments and attributes
  stay with their item.

  Spacing inside nested blocks is formatted the same way. Line endings (LF or
  CRLF) and a UTF-8 BOM are preserved. Only whitespace between sibling statements
  and items is edited. Strings, macros, templates and multiline expressions are
  never modified.

PRE-COMMIT
  Add a user script {HOOK_NAME}.d/{SCRIPT_NAME} before the built-in checks:
  run rustfmt and biome, then goh-blank --write, then check git diff and fail
  when formatting changed any file.
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format_rs(source: &str) -> String {
        format_source(Language::Rust, source).unwrap().output
    }

    fn format_js(source: &str) -> String {
        format_source(Language::JsTs, source).unwrap().output
    }

    #[test]
    fn rust_module_preserves_soft_groups_and_separates_items() {
        let source = "use std::fmt;\nuse std::io;\n\nuse crate::x;\n\n\nuse serde::X;\nfn one() {}\n\n\nmod alpha;\nmod beta;\n\nmod gamma;\n\nconst A: i32 = 1;\nconst B: i32 = 2;\n\npub const C: u8 = 3;\npub const D: u8 = 4;\n\n\nstruct Two;\n";
        let expected = "use std::fmt;\nuse std::io;\n\nuse crate::x;\n\nuse serde::X;\n\nfn one() {}\n\nmod alpha;\nmod beta;\n\nmod gamma;\n\nconst A: i32 = 1;\nconst B: i32 = 2;\n\npub const C: u8 = 3;\npub const D: u8 = 4;\n\nstruct Two;\n";
        assert_eq!(format_rs(source), expected);
    }

    #[test]
    fn rust_inline_mod_is_a_separate_paragraph() {
        let source = "mod alpha;\n\nmod beta;\nmod inline {\n    fn f() {}\n}\n";
        let expected = "mod alpha;\n\nmod beta;\n\nmod inline {\n    fn f() {}\n}\n";
        assert_eq!(format_rs(source), expected);
    }

    #[test]
    fn rust_block_preserves_let_and_simple_groups_and_isolates_compounds() {
        let source = "fn f() {\n    let a = 1;\n\n    let b = 2;\n    let c = 3;\n\n\n    a + b;\n    c;\n    if a > b {\n        work();\n    }\n    return;\n}\n";
        let expected = "fn f() {\n    let a = 1;\n\n    let b = 2;\n    let c = 3;\n\n    a + b;\n    c;\n\n    if a > b {\n        work();\n    }\n\n    return;\n}\n";
        assert_eq!(format_rs(source), expected);
    }

    #[test]
    fn rust_collapses_extra_blank_lines_and_container_boundaries() {
        let source = "fn f() {\n\n\n    let a = 1;\n\n\n\n    let b = 2;\n\n\n}\n";
        let expected = "fn f() {\n    let a = 1;\n\n    let b = 2;\n}\n";
        assert_eq!(format_rs(source), expected);
    }

    #[test]
    fn rust_keeps_trailing_leading_and_detached_comments() {
        let source = "fn f() {\n    let a = 1; // same line\n    // for b\n    let b = 2;\n\n    // section\n\n\n    if a > b {\n        work();\n    }\n}\n";
        let expected = "fn f() {\n    let a = 1; // same line\n    // for b\n    let b = 2;\n\n    // section\n\n    if a > b {\n        work();\n    }\n}\n";
        assert_eq!(format_rs(source), expected);
    }

    #[test]
    fn rust_keeps_doc_comments_and_attributes_with_item() {
        let source = "use a::b;\n/// docs\n#[derive(Debug)]\nstruct S;\nfn f() {\n    let a = 1;\n    /// docs\n    let b = 2;\n}\n";
        let expected = "use a::b;\n\n/// docs\n#[derive(Debug)]\nstruct S;\n\nfn f() {\n    let a = 1;\n    /// docs\n    let b = 2;\n}\n";
        assert_eq!(format_rs(source), expected);
    }

    #[test]
    fn rust_does_not_format_inside_multiline_expressions_or_macros() {
        let source = "fn f() {\n    let x = call(\n\n        1,\n\n        2,\n    );\n    let y = vec![\n\n        1,\n\n        2,\n    ];\n}\n";
        let expected = "fn f() {\n    let x = call(\n\n        1,\n\n        2,\n    );\n    let y = vec![\n\n        1,\n\n        2,\n    ];\n}\n";
        assert_eq!(format_rs(source), expected);
    }

    #[test]
    fn js_groups_imports_variables_and_simples() {
        let source = "import a from 'a';\n\n\nimport b from 'b';\nconst x = 1;\n\nconst y = 2;\nconsole.log(x + y);\nfoo();\nif (x) {\n  bar();\n}\nfunction g() {\n  return x;\n}\n";
        let expected = "import a from 'a';\n\nimport b from 'b';\n\nconst x = 1;\n\nconst y = 2;\nconsole.log(x + y);\nfoo();\n\nif (x) {\n  bar();\n}\n\nfunction g() {\n  return x;\n}\n";
        assert_eq!(format_js(source), expected);
    }

    #[test]
    fn js_class_methods_are_isolated_and_properties_group() {
        let source = "class C {\n  a = 1;\n\n  b = 2;\n\n\n  m() {\n    return this.a;\n  }\n  n() {\n    return this.b;\n  }\n}\n";
        let expected = "class C {\n  a = 1;\n\n  b = 2;\n\n  m() {\n    return this.a;\n  }\n\n  n() {\n    return this.b;\n  }\n}\n";
        assert_eq!(format_js(source), expected);
    }

    #[test]
    fn js_preserves_strings_templates_jsx_and_multiline_expressions() {
        let source = "function f() {\n  const s = `a\n\nb`;\n  const el = <div>\n\n    text\n\n  </div>;\n  const x = call(\n\n    1,\n\n  );\n  return s;\n}\n";
        let expected = "function f() {\n  const s = `a\n\nb`;\n  const el = <div>\n\n    text\n\n  </div>;\n  const x = call(\n\n    1,\n\n  );\n  return s;\n}\n";
        assert_eq!(format_js(source), expected);
    }

    #[test]
    fn js_comments_follow_the_same_attachment_rules() {
        let source = "function f() {\n  const a = 1; // same\n  // for b\n  const b = 2;\n\n  // section\n\n\n  if (a) {\n    work();\n  }\n}\n";
        let expected = "function f() {\n  const a = 1; // same\n  // for b\n  const b = 2;\n\n  // section\n\n  if (a) {\n    work();\n  }\n}\n";
        assert_eq!(format_js(source), expected);
    }

    #[test]
    fn preserves_crlf_and_bom() {
        let source = "\u{feff}fn f() {\r\n    let a = 1;\r\n\r\n    let b = 2;\r\n}\r\n";
        let expected = "\u{feff}fn f() {\r\n    let a = 1;\r\n\r\n    let b = 2;\r\n}\r\n";
        assert_eq!(format_rs(source), expected);
    }

    #[test]
    fn format_is_idempotent() {
        let source = "use a;\n\n\nuse b;\nfn f() {\n\n let x = 1;\n\n let y = 2;\n if x > y {\n   work();\n }\n return;\n\n}\n";
        let once = format_rs(source);
        let twice = format_rs(&once);
        assert_eq!(once, twice);
    }

    #[test]
    fn block_comments_keep_internal_blank_lines() {
        let rust = "fn f() {\n    let a = 1;\n    /* first\n\n\n    last */\n    let b = 2;\n}\n";
        assert_eq!(format_rs(rust), rust);
        let js = "function f() {\n  const a = 1;\n  /* first\n\n\n  last */\n  const b = 2;\n}\n";
        assert_eq!(format_js(js), js);
    }

    #[test]
    fn parse_failure_is_reported_and_not_rewritten() {
        let error = format_source(Language::Rust, "fn broken( {").unwrap_err();
        assert!(matches!(error, FormatError::Parse(_)), "{error:?}");
    }

    #[test]
    fn check_and_write_handle_parse_failures_and_broken_encoding() {
        let root = temp_root("check-write");
        let good = "fn f() {\n    let a = 1;\n    if a > 0 {}\n}\n";
        let expected = "fn f() {\n    let a = 1;\n\n    if a > 0 {}\n}\n";
        let bad = "fn broken( {\n";
        std::fs::write(root.join("good.rs"), good).unwrap();
        std::fs::write(root.join("bad.rs"), bad).unwrap();
        std::fs::write(root.join("broken.rs"), b"// \xe2\xe2\n").unwrap();

        let files = selected(&root, &["good.rs", "bad.rs", "broken.rs"]);
        let selection = Selection::Worktree(SelectedFiles::new(
            files.files.clone(),
            files.skipped.clone(),
            files.ignores.clone(),
        ));
        let report = check(&root, &selection).unwrap();
        assert!(report.failed());
        assert_eq!(report.findings.len(), 1, "{:?}", report.findings);
        assert_eq!(report.parse_failures().len(), 1);
        assert_eq!(report.parse_failures()[0].file, "bad.rs");
        assert_eq!(report.broken_encoding, vec!["broken.rs".to_string()]);
        assert_eq!(std::fs::read_to_string(root.join("good.rs")).unwrap(), good);

        let rewritten = rewrite(&root, &files).unwrap();
        assert!(rewritten.failed());
        assert_eq!(
            std::fs::read_to_string(root.join("good.rs")).unwrap(),
            expected
        );
        assert_eq!(std::fs::read_to_string(root.join("bad.rs")).unwrap(), bad);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn write_reports_success_and_rewrites_only_changed_files() {
        let root = temp_root("write-ok");
        let source = "fn f() {\n    let a = 1;\n    if a > 0 {}\n}\n";
        let expected = "fn f() {\n    let a = 1;\n\n    if a > 0 {}\n}\n";
        std::fs::write(root.join("a.rs"), source).unwrap();
        std::fs::write(root.join("b.txt"), source).unwrap();

        let files = selected(&root, &["a.rs", "b.txt"]);
        let report = rewrite(&root, &files).unwrap();
        assert!(!report.failed());
        assert_eq!(report.rewritten_files.len(), 1);
        assert_eq!(
            std::fs::read_to_string(root.join("a.rs")).unwrap(),
            expected
        );
        assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), source);

        let clean = rewrite(&root, &files).unwrap();
        assert!(!clean.failed());
        assert_eq!(clean.rewritten_files.len(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn temp_root(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("goh-blank-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn selected(root: &Path, files: &[&str]) -> SelectedFiles {
        let app = goh_core::AppPaths::new(
            std::env::temp_dir().join(format!("goh-blank-app-{}", std::process::id())),
        );
        SelectedFiles::new(
            files.iter().map(ToString::to_string).collect(),
            Vec::new(),
            goh_core::ignore::Ignores::for_root(root, &app),
        )
    }

    #[test]
    fn check_reports_line_and_expected_spacing_without_writing() {
        let source = "fn f() {\n    let a = 1;\n    if a > 0 {}\n}\n";
        let result = format_source(Language::Rust, source).unwrap();
        assert!(result.output.contains("let a = 1;\n\n    if a > 0"));
        assert_eq!(result.changes.len(), 1);
        assert_eq!(result.changes[0].line, 3);
        assert_eq!(result.changes[0].expected, Spacing::Blank);
    }

    #[test]
    fn help_lists_every_checked_extension() {
        let help = help();
        let tokens: Vec<&str> = help.split_whitespace().collect();

        for (language, extension) in Language::extensions() {
            if language == Language::JsTs || language == Language::Rust {
                assert!(
                    tokens.contains(&extension),
                    "blank help does not mention .{extension}"
                );
            }
        }
    }

    #[test]
    fn help_explains_script_order() {
        let help = help();
        assert!(help.contains(SCRIPT_NAME), "{help}");
        assert!(help.contains(HOOK_NAME), "{help}");
        assert!(help.contains("rustfmt"), "{help}");
        assert!(help.contains("biome"), "{help}");
        assert!(help.contains("git diff"), "{help}");
    }
}
