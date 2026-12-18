use crate::{
    ascii,
    common::AppPaths,
    error::{AppError, FailureCode},
    file_set,
    git_util::repo_root,
};
use clap::Args;

#[derive(Args, Debug)]
pub(super) struct AsciiArgs {
    #[command(flatten)]
    pub(super) files: file_set::FileSetArgs,
}

pub(super) fn command_ascii(args: &AsciiArgs, app: &AppPaths) -> Result<(), AppError> {
    let root = repo_root()?;
    let selection = file_set::collect(&root, args.files.mode(), app)?;
    let (findings, broken, skipped) = ascii::scan(&root, &selection)?;
    ascii::print_report(&findings, &broken, &skipped);

    if !findings.is_empty() || !broken.is_empty() {
        return Err(AppError::HookFailed(FailureCode::GENERIC));
    }

    Ok(())
}

pub(super) const LONG_ABOUT: &str = "Check test names and assert messages are ascii-only.";

pub(super) fn help() -> String {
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
  Nested repositories and ignored paths are skipped like in 'goh comments'.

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
        js_ts = crate::ascii::js_ts_extensions().join(" "),
        rust = crate::ascii::rust_extensions().join(" "),
        hook = crate::hooks::Check::Ascii.script_name(),
    )
}

#[cfg(test)]
mod tests {
    use crate::{comments, file_set};
    use std::path::Path;

    fn selection(root: &Path, files: &[&str]) -> file_set::Selection {
        file_set::Selection {
            files: files.iter().map(ToString::to_string).collect(),
            origin: crate::git_util::SourceOrigin::Worktree,
            skipped: Vec::new(),
            ignores: crate::check::goh_ignores(root, &crate::common::test_app("comments")),
        }
    }

    #[test]
    fn comments_pipeline_still_reports() {
        let root = std::env::temp_dir().join(format!("goh-comments-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.rs"), "// NOTE: русский текст\n").unwrap();

        let report = comments::run(
            &root,
            &selection(&root, &["a.rs"]),
            comments::Mode::Report,
            &crate::common::test_app("comments"),
        )
        .unwrap();
        assert_eq!(report.findings.len(), 1);
        assert!(matches!(
            report.findings[0].action,
            comments::rules::Action::NonAscii
        ));

        let _ = std::fs::remove_dir_all(&root);
    }
}
