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
