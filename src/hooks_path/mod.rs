use std::path::{Path, PathBuf};

use serde::Deserialize;

use goh_core::{AppPaths, CONFIG_FILE};

use crate::{common::BIN_DIR, error::AppError};

mod git;
mod previous;
#[cfg(test)]
mod tests;

use git::GitConfig;
use previous::{clear_previous_at, read_previous_at, save_previous_at};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HooksPathStatus {
    Healthy,
    Missing,
    Drifted(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InstallMode {
    KeepExisting,
    Overwrite,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InstallOutcome {
    AlreadyManaged,
    Set,
    Replaced(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UninstallOutcome {
    Restored(PathBuf),
    Removed,
    NotSet,
    Foreign(PathBuf),
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HooksPathFile {
    #[serde(default)]
    pub(crate) previous: Option<String>,
}

fn normalized(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

fn same_normalized(left: &str, right: &str) -> bool {
    #[cfg(windows)]
    {
        left.eq_ignore_ascii_case(right)
    }

    #[cfg(not(windows))]
    {
        left == right
    }
}

// NOTE: the config may point to a directory that no longer exists; canonicalize
// fails there, so the lexical path is kept to report the drift instead of
// hiding it behind an IO error.
fn canonical_or_identity(path: PathBuf) -> PathBuf {
    dunce::canonicalize(&path).unwrap_or(path)
}

pub(crate) fn classify(current: &Path, installed: &Path) -> HooksPathStatus {
    let current = canonical_or_identity(current.to_path_buf());
    let installed = canonical_or_identity(installed.to_path_buf());

    if same_normalized(&normalized(&current), &normalized(&installed)) {
        HooksPathStatus::Healthy
    } else {
        HooksPathStatus::Drifted(current)
    }
}

fn same_dir(left: &Path, right: &Path) -> bool {
    matches!(classify(left, right), HooksPathStatus::Healthy)
}

fn managed_dir(app: &AppPaths) -> PathBuf {
    app.dir().join(BIN_DIR)
}

pub(crate) fn installed_dir(app: &AppPaths) -> Result<PathBuf, AppError> {
    let dir = managed_dir(app);

    if !dir.is_dir() {
        return Err(AppError::HooksPathBinMissing(dir));
    }

    Ok(dunce::canonicalize(&dir)?)
}

pub(crate) fn status(installed: &Path) -> Result<HooksPathStatus, AppError> {
    GitConfig::default().status(installed)
}

pub(crate) fn install_global(
    app: &AppPaths,
    mode: InstallMode,
) -> Result<InstallOutcome, AppError> {
    install_global_at(
        &managed_dir(app),
        &config_path(app),
        &GitConfig::default(),
        mode,
    )
}

fn install_global_at(
    managed: &Path,
    config: &Path,
    git: &GitConfig,
    mode: InstallMode,
) -> Result<InstallOutcome, AppError> {
    match git.status(managed)? {
        HooksPathStatus::Healthy => Ok(InstallOutcome::AlreadyManaged),
        HooksPathStatus::Missing => {
            clear_previous_at(config)?;
            git.set_global(managed)?;
            Ok(InstallOutcome::Set)
        }
        HooksPathStatus::Drifted(current) => match mode {
            InstallMode::KeepExisting => Err(AppError::HooksPathDrift {
                expected: canonical_or_identity(managed.to_path_buf()),
                current,
            }),
            InstallMode::Overwrite => {
                save_previous_at(config, &current)?;
                git.set_global(managed)?;
                Ok(InstallOutcome::Replaced(current))
            }
        },
    }
}

pub(crate) fn uninstall_global(app: &AppPaths) -> Result<UninstallOutcome, AppError> {
    uninstall_global_at(&managed_dir(app), &config_path(app), &GitConfig::default())
}

fn uninstall_global_at(
    managed: &Path,
    config: &Path,
    git: &GitConfig,
) -> Result<UninstallOutcome, AppError> {
    let outcome = match git.status(managed)? {
        HooksPathStatus::Healthy => {
            let previous = read_previous_at(config)?;

            match previous {
                Some(previous) if !same_dir(&previous, managed) => {
                    git.set_global(&previous)?;
                    UninstallOutcome::Restored(previous)
                }
                _ => {
                    if git.unset_global()? {
                        UninstallOutcome::Removed
                    } else {
                        UninstallOutcome::NotSet
                    }
                }
            }
        }
        HooksPathStatus::Missing => UninstallOutcome::NotSet,
        HooksPathStatus::Drifted(current) => UninstallOutcome::Foreign(current),
    };

    clear_previous_at(config)?;
    Ok(outcome)
}

fn config_path(app: &AppPaths) -> PathBuf {
    app.dir().join(CONFIG_FILE)
}
