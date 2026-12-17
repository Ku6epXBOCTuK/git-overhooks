use std::path::Path;

use clap::Args;

use crate::{check, common::AppPaths, error::AppError, git_util, ignore::Ignores, walk};

use git_util::SourceOrigin;

#[derive(Args, Debug)]
pub(crate) struct FileSetArgs {
    #[arg(long, help = "Check every file in the repository except ignored ones")]
    all: bool,

    #[arg(
        long,
        conflicts_with = "all",
        help = "Check only staged files (the set the pre-commit hook sees)"
    )]
    staged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Changed,
    Staged,
    All,
}

impl FileSetArgs {
    pub(crate) fn mode(&self) -> Mode {
        if self.all {
            Mode::All
        } else if self.staged {
            Mode::Staged
        } else {
            Mode::Changed
        }
    }
}

pub(crate) struct Selection {
    pub(crate) files: Vec<String>,
    pub(crate) origin: SourceOrigin,
    pub(crate) skipped: Vec<String>,
    pub(crate) ignores: Ignores,
}

pub(crate) fn collect(root: &Path, mode: Mode, app: &AppPaths) -> Result<Selection, AppError> {
    let mut ignores = check::goh_ignores(root, app);

    let (files, origin, skipped) = match mode {
        Mode::All => {
            let walked = walk::collect(root, &mut ignores);
            (
                walked.files,
                SourceOrigin::Worktree,
                walked.skipped_repositories,
            )
        }
        Mode::Changed | Mode::Staged => {
            let origin = if mode == Mode::Staged {
                SourceOrigin::Index
            } else {
                SourceOrigin::Worktree
            };
            let files = git_util::collect_files(root, origin)?;
            let (kept, skipped) = check::filter_nested(root, &files);
            (kept, origin, skipped)
        }
    };

    Ok(Selection {
        files,
        origin,
        skipped,
        ignores,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(root: &Path, args: &[&str]) {
        let hooks = std::env::temp_dir().join(format!("goh-no-hooks-{}", std::process::id()));
        std::fs::create_dir_all(&hooks).unwrap();
        let disable = format!("core.hooksPath={}", hooks.display());
        let mut git_args = vec!["-c", disable.as_str()];
        git_args.extend_from_slice(args);
        git_util::git(root, &git_args).unwrap();
    }

    fn repo(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("goh-fileset-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        git_util::git(&root, &["init", "-q"]).unwrap();
        git_util::git(&root, &["config", "user.email", "test@example.com"]).unwrap();
        git_util::git(&root, &["config", "user.name", "Test"]).unwrap();
        commit(&root, &["commit", "-q", "--allow-empty", "-m", "init"]);
        root
    }

    fn fixture(root: &Path) {
        std::fs::write(root.join(".gitignore"), "ignored.rs\n").unwrap();
        std::fs::write(root.join("staged.rs"), "// NOTE: staged\n").unwrap();
        std::fs::write(root.join("modified.rs"), "// NOTE: base\n").unwrap();
        std::fs::write(root.join("ignored.rs"), "// NOTE: ignored\n").unwrap();
        git_util::git(root, &["add", "staged.rs", "modified.rs", ".gitignore"]).unwrap();
        commit(root, &["commit", "-qm", "base"]);
        std::fs::write(root.join("staged.rs"), "// NOTE: staged worktree\n").unwrap();
        git_util::git(root, &["add", "staged.rs"]).unwrap();
        std::fs::write(root.join("staged.rs"), "// NOTE: staged then edited\n").unwrap();
        std::fs::write(root.join("modified.rs"), "// NOTE: modified worktree\n").unwrap();
        std::fs::write(root.join("untracked.rs"), "// NOTE: untracked\n").unwrap();
    }

    #[test]
    fn changed_includes_staged_modified_and_untracked() {
        let root = repo("changed");
        fixture(&root);

        let app = crate::common::test_app("file-set");
        let selection = collect(&root, Mode::Changed, &app).unwrap();
        assert_eq!(selection.origin, SourceOrigin::Worktree);
        for file in ["staged.rs", "modified.rs", "untracked.rs"] {
            assert!(selection.files.iter().any(|path| path == file), "{file}");
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_uses_only_the_index() {
        let root = repo("staged");
        fixture(&root);

        let app = crate::common::test_app("file-set");
        let selection = collect(&root, Mode::Staged, &app).unwrap();
        assert_eq!(selection.origin, SourceOrigin::Index);
        assert_eq!(selection.files, vec!["staged.rs"]);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn all_walks_untracked_and_respects_ignores() {
        let root = repo("all");
        fixture(&root);

        let app = crate::common::test_app("file-set");
        let selection = collect(&root, Mode::All, &app).unwrap();
        assert_eq!(selection.origin, SourceOrigin::Worktree);
        assert!(selection.files.iter().any(|path| path == "untracked.rs"));
        assert!(!selection.files.iter().any(|path| path == "ignored.rs"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
