use std::{
    fs::create_dir_all,
    io::IsTerminal,
    path::{Path, PathBuf},
};

use crate::error::AppError;

pub(crate) const HOOKS_DIR: &str = "hooks.d";
pub(crate) const REPO_HOOKS_DIR: &str = ".git-overhooks";
pub(crate) const BIN_DIR: &str = "bin";

pub(crate) const CONFIG_FILE: &str = "goh.toml";
pub(crate) const IGNORE_FILE: &str = ".gohignore";

pub(crate) const GIT_HOOKS: &[&str] = &[
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-rebase",
    "post-rewrite",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-auto-gc",
    "pre-receive",
    "update",
    "post-receive",
];

#[derive(Debug, Clone)]
pub(crate) struct AppPaths {
    dir: PathBuf,
}

impl AppPaths {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }
}

#[cfg(test)]
pub(crate) fn test_app(name: &str) -> AppPaths {
    AppPaths::new(std::env::temp_dir().join(format!("goh-test-app-{name}-{}", std::process::id())))
}

/// NOTE: warnings must stand out from the hook output but tracing adds a
/// timestamp and a target, so the user-facing lines are printed here instead.
pub(crate) fn warn_user(message: impl std::fmt::Display) {
    let colored = std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none();

    if colored {
        eprintln!("\x1b[33m[goh] {message}\x1b[0m");
    } else {
        eprintln!("[goh] {message}");
    }
}

pub(crate) fn use_dir<T>(base: &Path, inner_dir: T) -> Result<PathBuf, AppError>
where
    T: AsRef<Path>,
{
    let path = base.join(inner_dir);
    if !path.exists() {
        create_dir_all(&path)?;
    }

    Ok(path)
}
