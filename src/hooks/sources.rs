use std::path::{Path, PathBuf};

use crate::{
    common::{AppPaths, GIT_HOOKS, HOOKS_DIR, REPO_HOOKS_DIR, use_dir},
    error::AppError,
    git_util::RepoPaths,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceKind {
    Global,
    WorkingCopy,
    Project,
    Husky,
    GitHooks,
    Native,
}

pub(crate) const SOURCE_ORDER: [SourceKind; 6] = [
    SourceKind::Global,
    SourceKind::WorkingCopy,
    SourceKind::Project,
    SourceKind::Husky,
    SourceKind::GitHooks,
    SourceKind::Native,
];

impl SourceKind {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::WorkingCopy => "working copy",
            Self::Project => "project",
            Self::Husky => "husky",
            Self::GitHooks => ".git-hooks",
            Self::Native => "native",
        }
    }

    const fn location(self) -> &'static str {
        match self {
            Self::Global => "~/.config/goh/hooks.d/<hook>.d",
            Self::WorkingCopy => "<git-dir>/.git-overhooks/<hook>.d",
            Self::Project => "<root>/.git-overhooks/<hook>.d",
            Self::Husky => ".husky/<hook> or .husky/_/<hook>",
            Self::GitHooks => ".git-hooks/<hook>",
            Self::Native => "<git-dir>/hooks/<hook>",
        }
    }

    fn resolve(self, paths: &HookPaths, hook: &str) -> Option<HookSource> {
        let dir = |base: &Path| HookSource::Dir(hook_dir(base, hook));

        match self {
            Self::Global => Some(HookSource::GlobalDir(hook_dir(&paths.global, hook))),
            Self::WorkingCopy => paths.local.as_deref().map(dir),
            Self::Project => paths.project.as_deref().map(dir),
            Self::Husky => {
                let root = paths.root.as_deref()?;
                let direct = root.join(".husky").join(hook);
                if direct.is_file() {
                    return Some(HookSource::File(direct));
                }
                let inner = root.join(".husky").join("_").join(hook);
                inner.is_file().then_some(HookSource::File(inner))
            }
            Self::GitHooks => {
                let path = paths.root.as_deref()?.join(".git-hooks").join(hook);
                path.is_file().then_some(HookSource::File(path))
            }
            Self::Native => {
                let path = paths.native_hooks.as_deref()?.join(hook);
                path.is_file().then_some(HookSource::File(path))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HookSource {
    GlobalDir(PathBuf),
    Dir(PathBuf),
    File(PathBuf),
}

#[derive(Debug, Clone)]
pub(crate) struct HookPaths {
    pub(crate) global: PathBuf,
    pub(crate) local: Option<PathBuf>,
    pub(crate) project: Option<PathBuf>,
    pub(crate) root: Option<PathBuf>,
    pub(crate) native_hooks: Option<PathBuf>,
}

impl HookPaths {
    pub(crate) fn discover(app: &AppPaths) -> Result<Self, AppError> {
        let global = app.dir().join(HOOKS_DIR);
        let repo = RepoPaths::discover_optional()?;

        Ok(Self {
            global,
            local: repo.as_ref().map(|repo| repo.git_dir.join(REPO_HOOKS_DIR)),
            project: repo.as_ref().map(|repo| repo.root.join(REPO_HOOKS_DIR)),
            native_hooks: repo.as_ref().map(|repo| repo.git_dir.join("hooks")),
            root: repo.map(|repo| repo.root),
        })
    }

    pub(crate) fn sources(&self, hook: &str) -> Vec<HookSource> {
        SOURCE_ORDER
            .iter()
            .filter_map(|kind| kind.resolve(self, hook))
            .collect()
    }
}

pub(crate) fn hook_dir(base: &Path, hook: &str) -> PathBuf {
    base.join(format!("{hook}.d"))
}

pub(crate) fn help_rows() -> String {
    let width = SOURCE_ORDER
        .iter()
        .map(|kind| kind.label().len())
        .max()
        .unwrap_or(0)
        + 2;

    SOURCE_ORDER
        .iter()
        .map(|kind| format!("  {:<width$}{}", kind.label(), kind.location()))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn init_repo(repo: &RepoPaths) -> Result<(), AppError> {
    create_hook_dirs(&repo.root.join(REPO_HOOKS_DIR))?;
    create_hook_dirs(&repo.git_dir.join(REPO_HOOKS_DIR))?;
    Ok(())
}

fn create_hook_dirs(base: &Path) -> Result<(), AppError> {
    for hook in GIT_HOOKS {
        use_dir(base, format!("{hook}.d"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    struct Fixture {
        base: PathBuf,
    }

    impl Fixture {
        fn new(test: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("goh-sources-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&base);
            Self { base }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn sources_follow_documented_order() {
        let fixture = Fixture::new("order");
        let global = fixture.base.join("hooks.d");
        let local = fixture.base.join("local");
        let project = fixture.base.join("project");
        let git_dir = fixture.base.join("git");
        let native = git_dir.join("hooks");
        let root = fixture.base.join("work");

        for dir in [
            hook_dir(&global, "pre-push"),
            hook_dir(&local, "pre-push"),
            hook_dir(&project, "pre-push"),
            native.clone(),
            root.join(".husky"),
            root.join(".git-hooks"),
        ] {
            fs::create_dir_all(dir).unwrap();
        }
        for (dir, name) in [
            (&global, "global"),
            (&local, "local"),
            (&project, "project"),
        ] {
            fs::write(hook_dir(dir, "pre-push").join(name), "exit 0\n").unwrap();
        }
        for dir in [root.join(".husky"), root.join(".git-hooks"), native.clone()] {
            fs::write(dir.join("pre-push"), "exit 0\n").unwrap();
        }

        let paths = HookPaths {
            global,
            local: Some(local),
            project: Some(project),
            root: Some(root),
            native_hooks: Some(native),
        };
        let hook = "pre-push";
        assert_eq!(
            paths.sources(hook),
            vec![
                HookSource::GlobalDir(hook_dir(&paths.global, hook)),
                HookSource::Dir(hook_dir(paths.local.as_ref().unwrap(), hook)),
                HookSource::Dir(hook_dir(paths.project.as_ref().unwrap(), hook)),
                HookSource::File(paths.root.as_ref().unwrap().join(".husky").join(hook)),
                HookSource::File(paths.root.as_ref().unwrap().join(".git-hooks").join(hook)),
                HookSource::File(paths.native_hooks.as_ref().unwrap().join(hook)),
            ]
        );
    }

    #[test]
    fn help_rows_follow_source_order() {
        let rows = help_rows();
        let mut offset = 0;

        for kind in SOURCE_ORDER {
            let label = kind.label();
            let position = rows[offset..].find(label).expect("source label is missing");
            offset += position + label.len();
            assert!(
                rows.contains(kind.location()),
                "location is missing: {label}"
            );
        }
    }

    #[test]
    fn init_repo_creates_both_trees_and_can_be_repeated() {
        let fixture = Fixture::new("init");
        let repo = RepoPaths {
            root: fixture.base.join("work"),
            git_dir: fixture.base.join("git"),
        };

        init_repo(&repo).unwrap();
        init_repo(&repo).unwrap();

        for base in [&repo.root, &repo.git_dir] {
            for hook in GIT_HOOKS {
                assert!(base.join(REPO_HOOKS_DIR).join(format!("{hook}.d")).is_dir());
            }
        }
    }
}
