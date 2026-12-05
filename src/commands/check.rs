use clap::Args;
use tracing::info;

use crate::{
    error::AppError,
    hooks_path::{self, HooksPathStatus},
};

#[derive(Args, Debug)]
pub struct CheckArgs {}

pub fn command_check(_args: &CheckArgs) -> Result<(), AppError> {
    let installed = hooks_path::installed_dir()?;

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
