use clap::Args;
use tracing::info;

use crate::{
    common::AppPaths,
    error::AppError,
    hooks_path::{self, HooksPathStatus},
};

#[derive(Args, Debug)]
pub(super) struct CheckArgs {}

pub(super) fn command_check(_args: &CheckArgs, app: &AppPaths) -> Result<(), AppError> {
    let installed = hooks_path::installed_dir(app)?;

    match hooks_path::status(&installed)? {
        HooksPathStatus::Healthy => {
            info!("core.hooksPath points to {}", installed.display());
            Ok(())
        }
        HooksPathStatus::Missing => Err(AppError::HooksPathMissing),
        HooksPathStatus::Drifted(current) => Err(AppError::HooksPathDrift {
            current,
            expected: installed,
        }),
    }
}

pub(super) const LONG_ABOUT: &str =
    "Compare the global core.hooksPath with the installed hooks directory.";

pub(super) const AFTER_LONG_HELP: &str = r"EXIT CODES
  0  core.hooksPath points to the installed hooks directory
  1  git failed or the hooks directory is missing
  2  core.hooksPath is unset or points elsewhere; run `goh install` or `goh install --force`";
