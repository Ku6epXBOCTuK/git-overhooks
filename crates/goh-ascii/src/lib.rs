use std::path::Path;

use goh_core::{Language, file_set::Selection, scan};

mod js;
mod rs;

pub const NAME: &str = "ascii";
pub const SCRIPT_NAME: &str = "02-ascii.sh";
pub const HOOK_NAME: &str = "pre-commit";
pub const DESCRIPTION: &str = "ascii test names and messages";
pub const LONG_ABOUT: &str = "Check test names and assert messages are ascii-only.";

#[cfg(test)]
fn test_app(name: &str) -> goh_core::AppPaths {
    goh_core::AppPaths::new(
        std::env::temp_dir().join(format!("goh-test-app-{name}-{}", std::process::id())),
    )
}

/// NOTE: dispatch by language; languages without a scanner produce no
/// findings until one is added.
pub(crate) fn check(language: Language, source: &str, file: &str) -> Vec<Finding> {
    match language {
        Language::JsTs => js::check(source, file),
        Language::Rust => rs::check(source, file),
        _ => Vec::new(),
    }
}

/// NOTE: a regex literal (JS) is tokenized as plain punctuation, so a pattern
/// like `/it\("..."/` could confuse the matcher; that is accepted as a rare
/// trade-off for not building a full parser.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident { text: String, line: usize },
    Str { text: String, line: usize },
    Punct(char),
}

fn ident_text(token: &Tok) -> Option<&str> {
    match token {
        Tok::Ident { text, .. } => Some(text),
        _ => None,
    }
}

fn string_at(tokens: &[Tok], index: usize) -> Option<(usize, String)> {
    match &tokens[index] {
        Tok::Str { text, line } => Some((*line, text.clone())),
        _ => None,
    }
}

/// NOTE: returns the tokens directly inside the parentheses (depth one) and the
/// index right after the closing one. Unmatched parentheses give None, so a
/// partial file never produces a wrong title.
fn paren_args(tokens: &[Tok], open: usize) -> Option<(Vec<usize>, usize)> {
    if !matches!(tokens.get(open), Some(Tok::Punct('('))) {
        return None;
    }

    let mut depth = 0usize;
    let mut direct = Vec::new();

    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token {
            Tok::Punct('(') => depth += 1,
            Tok::Punct(')') => {
                depth -= 1;

                if depth == 0 {
                    return Some((direct, index + 1));
                }
            }
            _ if depth == 1 => direct.push(index),
            _ => {}
        }
    }

    None
}

fn push_finding(findings: &mut Vec<Finding>, file: &str, line: usize, kind: Kind, text: String) {
    if !text.is_ascii() {
        findings.push(Finding {
            file: file.to_string(),
            line,
            kind,
            text,
        });
    }
}

pub(crate) fn js_ts_extensions() -> Vec<&'static str> {
    extensions_of(Language::JsTs)
}

pub(crate) fn rust_extensions() -> Vec<&'static str> {
    extensions_of(Language::Rust)
}

fn extensions_of(language: Language) -> Vec<&'static str> {
    Language::extensions()
        .filter_map(|(candidate, extension)| (candidate == language).then_some(extension))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    // NOTE: Name of a test: it("...") or the function of a #[test].
    Title,
    // NOTE: Message text of an assertion.
    Assert,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) kind: Kind,
    // NOTE: The offending literal as it is written in the source.
    pub(crate) text: String,
}

#[derive(Debug)]
pub struct Report {
    findings: Vec<Finding>,
    broken_encoding: Vec<String>,
    skipped_repositories: Vec<String>,
}

impl Report {
    #[must_use]
    pub fn failed(&self) -> bool {
        !self.findings.is_empty() || !self.broken_encoding.is_empty()
    }
}

const SNIPPET_MAX: usize = 60;

fn snippet(text: &str) -> String {
    if text.chars().count() <= SNIPPET_MAX {
        return text.to_string();
    }

    let cut: String = text.chars().take(SNIPPET_MAX).collect();
    format!("{cut}...")
}

fn describe(finding: &Finding) -> String {
    let text = snippet(&finding.text);

    match finding.kind {
        Kind::Title => format!("non-ascii characters in the test title: \"{text}\""),
        Kind::Assert => format!("non-ascii characters in the assert message: \"{text}\""),
    }
}

pub fn print_report(report: &Report) {
    let issues = report.findings.len() + report.broken_encoding.len();

    if issues == 0 {
        println!("[goh] ascii: ok");
    } else {
        for finding in &report.findings {
            println!(
                "[goh] {}:{}: {}",
                finding.file,
                finding.line,
                describe(finding)
            );
        }

        for file in &report.broken_encoding {
            println!("[goh] {file}: not valid UTF-8, skipped (broken encoding? re-save as UTF-8)");
        }

        println!("[goh] {issues} issue(s) found");
    }

    for repository in &report.skipped_repositories {
        println!("[goh] skipped nested repository: {repository}");
    }
}

/// # Errors
/// Returns [`goh_core::Error`] when a selected file cannot be read or git fails.
pub fn scan(root: &Path, selection: &Selection) -> Result<Report, goh_core::Error> {
    let files = selection.files();
    let outcome = scan::read_files(
        root,
        &files.files,
        &files.ignores,
        selection.origin(),
        |file, language, source| {
            // NOTE: the check never rewrites anything, non-ascii is reported
            // and left for the author to fix.
            check(language, source, file)
        },
    )?;

    Ok(Report {
        findings: outcome.findings,
        broken_encoding: outcome.broken_encoding,
        skipped_repositories: files.skipped.clone(),
    })
}

#[must_use]
pub fn help() -> String {
    format!(
        r#"WHY
  Non-ascii titles and messages can break when tests run on another machine
  with a different encoding. Everything reported must be ascii in the source.

CHECKED FILES
  default:   staged, modified and untracked files
  --staged:  staged files only, the content is read from the git index
  --all:     every file in the repository except ignored ones
  A file is checked when its extension is one of:
    {js_ts}   (test frameworks: it, test, describe, specify)
    {rust}                              (Rust: #[test] functions)
  Other files are not checked. Binary and unreadable files are skipped.
  A checked file that is not valid UTF-8 is a finding: broken encoding,
  re-save it as UTF-8. Real binaries are recognized by NUL or control bytes
  (an MPEG video also carries the .ts name) and are skipped silently.
  Nested repositories and ignored paths are skipped like in 'goh-comments'.

TITLES
  JS/TS: the first string argument of it(), test(), describe(), specify(),
  including modifier chains like test.skip(), it.each(table)(title) and
  it.each`table`(title).
  Rust: the function name of a #[test] (other attributes between are fine).

ASSERT MESSAGES
  JS/TS: the last pure string argument of assert() and expect()
  (assert(cond, "msg"), expect(value, "msg")).
  Rust: the message literal of assert!, assert_eq!, assert_ne!, debug_assert*!
  and the first literal of panic!() and .expect().

PASSED
  Escaped unicode (\\uXXXX, \\u{{...}}) is ascii in the source and passes.
  Strings inside comments or nested calls are not messages and are ignored.

WRITE MODE
  There is none: nothing is rewritten, the problems are only reported.

EXIT CODE
  0  everything is ascii
  1  non-ascii found, the hook {hook} fails the commit"#,
        js_ts = js_ts_extensions().join(" "),
        rust = rust_extensions().join(" "),
        hook = crate::SCRIPT_NAME,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use goh_core::file_set::SelectedFiles;
    use std::fs;

    fn repo(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn selection(root: &Path, files: &[&str]) -> Selection {
        Selection::Worktree(SelectedFiles::new(
            files.iter().map(ToString::to_string).collect(),
            Vec::new(),
            goh_core::ignore::Ignores::for_root(root, &crate::test_app("ascii")),
        ))
    }

    #[test]
    fn message_names_the_kind() {
        let title = Finding {
            file: "a.ts".to_string(),
            line: 3,
            kind: Kind::Title,
            text: "тест".to_string(),
        };
        let assert_message = Finding {
            file: "a.ts".to_string(),
            line: 4,
            kind: Kind::Assert,
            text: "сообщение".to_string(),
        };
        assert!(describe(&title).contains("test title"));
        assert!(describe(&assert_message).contains("assert message"));
    }

    #[test]
    fn long_snippet_is_cut() {
        let long = "ж".repeat(SNIPPET_MAX + 10);
        let cut = snippet(&long);
        assert_eq!(cut.chars().count(), SNIPPET_MAX + 3);
        assert!(cut.ends_with("..."));
        assert_eq!(snippet("короткий"), "короткий");
    }

    #[test]
    fn dispatch_is_wired_to_comments_pipeline() {
        // NOTE: the real pipeline is exercised through scan_files, the same
        // path the pre-commit hook takes.
        let root = repo("goh-ascii");
        fs::write(root.join("a.test.ts"), "it(\"тест\");\n").unwrap();
        fs::write(root.join("b.rs"), "#[test]\nfn проверка() {}\n").unwrap();
        fs::write(root.join("c.md"), "it(\"тест\");\n").unwrap();

        let selected = selection(&root, &["a.test.ts", "b.rs", "c.md"]);
        let report = scan(&root, &selected).unwrap();
        let mut names: Vec<&str> = report
            .findings
            .iter()
            .map(|finding| finding.file.as_str())
            .collect();
        names.sort_unstable();
        assert_eq!(names, vec!["a.test.ts", "b.rs"]);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn every_js_ts_extension_is_checked() {
        let root = repo("goh-ascii-extensions");

        for extension in js_ts_extensions() {
            let file = format!("a.test.{extension}");
            fs::write(root.join(&file), "it(\"тест\");\n").unwrap();
            let selected = selection(&root, &[file.as_str()]);
            let report = scan(&root, &selected).unwrap();
            assert_eq!(report.findings.len(), 1, "{file}");
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn every_rust_extension_is_checked() {
        let root = repo("goh-ascii-rust-extensions");

        for extension in rust_extensions() {
            let file = format!("lib.{extension}");
            fs::write(root.join(&file), "#[test]\nfn проверка() {}\n").unwrap();
            let selected = selection(&root, &[file.as_str()]);
            let report = scan(&root, &selected).unwrap();
            assert_eq!(report.findings.len(), 1, "{file}");
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn binary_and_broken_files_are_handled_like_comments() {
        let root = repo("goh-ascii-binary");
        fs::write(root.join("video.ts"), b"G\x00\x00\x00data\x00").unwrap();
        fs::write(root.join("broken.rs"), b"#[test]\nfn \xe2\xe2\xe2() {}\n").unwrap();
        fs::write(root.join("ok.test.ts"), "it(\"ok\");\n").unwrap();

        let selected = selection(&root, &["video.ts", "broken.rs", "ok.test.ts"]);
        let report = scan(&root, &selected).unwrap();
        assert_eq!(report.findings.len(), 0);
        assert_eq!(report.broken_encoding, vec!["broken.rs".to_string()]);

        let _ = fs::remove_dir_all(&root);
    }
}
