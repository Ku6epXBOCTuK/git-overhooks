use std::path::Path;

use crate::{
    AppPaths, Error,
    git_util::{self, SourceOrigin},
    ignore::Ignores,
    scan, walk,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    Changed,
    Staged,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WorktreeMode {
    Changed,
    All,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct SelectedFiles {
    pub files: Vec<String>,
    pub skipped: Vec<String>,
    pub ignores: Ignores,
}

impl SelectedFiles {
    #[must_use]
    pub fn new(files: Vec<String>, skipped: Vec<String>, ignores: Ignores) -> Self {
        Self {
            files,
            skipped,
            ignores,
        }
    }
}

#[derive(Debug)]
#[non_exhaustive]
pub enum Selection {
    Index(SelectedFiles),
    Worktree(SelectedFiles),
}

impl Selection {
    #[must_use]
    pub fn files(&self) -> &SelectedFiles {
        match self {
            Self::Index(files) | Self::Worktree(files) => files,
        }
    }

    #[must_use]
    pub fn origin(&self) -> SourceOrigin {
        match self {
            Self::Index(_) => SourceOrigin::Index,
            Self::Worktree(_) => SourceOrigin::Worktree,
        }
    }
}

/// # Errors
/// Returns [`Error`] when file selection or repository discovery fails.
pub fn collect(root: &Path, mode: Mode, app: &AppPaths) -> Result<Selection, Error> {
    let ignores = Ignores::for_root(root, app);

    match mode {
        Mode::All => Ok(Selection::Worktree(collect_worktree_with_ignores(
            root,
            WorktreeMode::All,
            ignores,
        )?)),
        Mode::Changed => Ok(Selection::Worktree(collect_worktree_with_ignores(
            root,
            WorktreeMode::Changed,
            ignores,
        )?)),
        Mode::Staged => {
            let files = git_util::collect_files(root, SourceOrigin::Index)?;
            let (files, skipped) = scan::filter_nested(root, &files);
            Ok(Selection::Index(SelectedFiles {
                files,
                skipped,
                ignores,
            }))
        }
    }
}

/// # Errors
/// Returns [`Error`] when walking or reading repository files fails.
pub fn collect_worktree(
    root: &Path,
    mode: WorktreeMode,
    app: &AppPaths,
) -> Result<SelectedFiles, Error> {
    let ignores = Ignores::for_root(root, app);
    collect_worktree_with_ignores(root, mode, ignores)
}

fn collect_worktree_with_ignores(
    root: &Path,
    mode: WorktreeMode,
    mut ignores: Ignores,
) -> Result<SelectedFiles, Error> {
    match mode {
        WorktreeMode::All => {
            let walked = walk::collect(root, &mut ignores);
            Ok(SelectedFiles {
                files: walked.files,
                skipped: walked.skipped_repositories,
                ignores,
            })
        }
        WorktreeMode::Changed => {
            let files = git_util::collect_files(root, SourceOrigin::Worktree)?;
            let (files, skipped) = scan::filter_nested(root, &files);
            Ok(SelectedFiles {
                files,
                skipped,
                ignores,
            })
        }
    }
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

        let app = crate::test_app("file-set");
        let selection = collect(&root, Mode::Changed, &app).unwrap();
        assert_eq!(selection.origin(), SourceOrigin::Worktree);
        let files = &selection.files().files;

        for file in ["staged.rs", "modified.rs", "untracked.rs"] {
            assert!(files.iter().any(|path| path == file), "{file}");
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_uses_only_the_index() {
        let root = repo("staged");
        fixture(&root);

        let app = crate::test_app("file-set");
        let selection = collect(&root, Mode::Staged, &app).unwrap();
        assert_eq!(selection.origin(), SourceOrigin::Index);
        assert_eq!(selection.files().files, vec!["staged.rs"]);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn all_walks_untracked_and_respects_ignores() {
        let root = repo("all");
        fixture(&root);

        let app = crate::test_app("file-set");
        let selection = collect(&root, Mode::All, &app).unwrap();
        assert_eq!(selection.origin(), SourceOrigin::Worktree);
        let files = &selection.files().files;
        assert!(files.iter().any(|path| path == "untracked.rs"));
        assert!(!files.iter().any(|path| path == "ignored.rs"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
