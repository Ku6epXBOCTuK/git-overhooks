use std::path::Path;

use clap::Args;

use crate::{check, error::AppError, git_util, ignore::Ignores, walk};

#[derive(Args, Debug)]
pub struct FileSetArgs {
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
pub enum Mode {
    Changed,
    Staged,
    All,
}

impl FileSetArgs {
    pub fn mode(&self) -> Mode {
        if self.all {
            Mode::All
        } else if self.staged {
            Mode::Staged
        } else {
            Mode::Changed
        }
    }
}

pub struct Selection {
    pub files: Vec<String>,
    pub staged: bool,
    pub skipped: Vec<String>,
    pub ignores: Ignores,
}

pub fn collect(root: &Path, mode: Mode) -> Result<Selection, AppError> {
    let mut ignores = check::goh_ignores(root);

    let (files, staged, skipped) = match mode {
        Mode::All => {
            let walked = walk::collect(root, &mut ignores);
            (walked.files, false, walked.skipped_repositories)
        }
        Mode::Changed | Mode::Staged => {
            let staged = mode == Mode::Staged;
            let files = git_util::collect_files(root, staged)?;
            let (kept, skipped) = check::filter_nested(root, &files);
            (kept, staged, skipped)
        }
    };

    Ok(Selection {
        files,
        staged,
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

        let selection = collect(&root, Mode::Changed).unwrap();
        assert!(!selection.staged);
        for file in ["staged.rs", "modified.rs", "untracked.rs"] {
            assert!(selection.files.iter().any(|path| path == file), "{file}");
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_uses_only_the_index() {
        let root = repo("staged");
        fixture(&root);

        let selection = collect(&root, Mode::Staged).unwrap();
        assert!(selection.staged);
        assert_eq!(selection.files, vec!["staged.rs"]);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn all_walks_untracked_and_respects_ignores() {
        let root = repo("all");
        fixture(&root);

        let selection = collect(&root, Mode::All).unwrap();
        assert!(!selection.staged);
        assert!(selection.files.iter().any(|path| path == "untracked.rs"));
        assert!(!selection.files.iter().any(|path| path == "ignored.rs"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
