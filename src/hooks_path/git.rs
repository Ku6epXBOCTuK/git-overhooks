use std::{
    path::{Path, PathBuf},
    process::Command,
};

use crate::error::AppError;

use super::{HooksPathStatus, classify};

#[derive(Debug, Default)]
pub(super) struct GitConfig {
    pub(super) global: Option<PathBuf>,
}

impl GitConfig {
    pub(super) fn command(&self) -> Command {
        let mut command = Command::new("git");

        if let Some(path) = &self.global {
            command.env("GIT_CONFIG_GLOBAL", path);
        }

        command
    }

    pub(super) fn current_global(&self) -> Result<Option<PathBuf>, AppError> {
        let output = self
            .command()
            .args(["config", "--global", "--get", "core.hooksPath"])
            .output()?;

        match output.status.code() {
            Some(0) => {
                let value =
                    std::str::from_utf8(&output.stdout).map_err(|err| AppError::GitConfig {
                        detail: err.to_string(),
                    })?;
                let value = value.trim();

                if value.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(PathBuf::from(value)))
                }
            }
            Some(1) => Ok(None),
            _ => Err(git_config_error(&output)),
        }
    }

    pub(super) fn set_global(&self, path: &Path) -> Result<(), AppError> {
        let status = self
            .command()
            .args(["config", "--global", "core.hooksPath"])
            .arg(path)
            .status()?;

        if status.success() {
            Ok(())
        } else {
            Err(AppError::GitConfig {
                detail: format!("git config exited with {status}"),
            })
        }
    }

    pub(super) fn unset_global(&self) -> Result<bool, AppError> {
        let output = self
            .command()
            .args(["config", "--global", "--unset-all", "core.hooksPath"])
            .output()?;

        match output.status.code() {
            Some(0) => Ok(true),
            Some(5) => Ok(false),
            _ => Err(git_config_error(&output)),
        }
    }

    pub(super) fn status(&self, managed: &Path) -> Result<HooksPathStatus, AppError> {
        match self.current_global()? {
            None => Ok(HooksPathStatus::Missing),
            Some(current) => Ok(classify(&current, managed)),
        }
    }
}

fn git_config_error(output: &std::process::Output) -> AppError {
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
    AppError::GitConfig {
        detail: if detail.is_empty() {
            format!("git config exited with {}", output.status)
        } else {
            detail
        },
    }
}
