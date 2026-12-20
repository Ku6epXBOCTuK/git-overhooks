use std::fs;

use crate::{
    common::AppPaths,
    error::AppError,
    hooks_path::{self, UninstallOutcome},
};
use clap::Args;
use tracing::{info, warn};

#[derive(Args, Debug)]
pub(super) struct UninstallArgs {
    #[arg(short, long, help = "Remove ~/.config/goh with all hook files")]
    remove_files: bool,
}

pub(super) fn command_uninstall(args: &UninstallArgs, app: &AppPaths) -> Result<(), AppError> {
    info!("Uninstalling ...");

    match hooks_path::uninstall_global(app)? {
        UninstallOutcome::Restored(previous) => {
            info!("core.hooksPath restored to {}", previous.display());
        }
        UninstallOutcome::Removed => {
            info!("core.hooksPath removed");
        }
        UninstallOutcome::NotSet => {
            warn!("core.hooksPath was not set, nothing to restore");
        }
        UninstallOutcome::Foreign(current) => {
            warn!(
                "core.hooksPath points to {}, left unchanged",
                current.display()
            );
        }
    }

    if args.remove_files {
        let dir = app.dir();

        if dir.exists() {
            fs::remove_dir_all(dir)?;
            info!("Removed app dir: {}", dir.display());
        }
    }

    info!("Uninstall ok");
    Ok(())
}
