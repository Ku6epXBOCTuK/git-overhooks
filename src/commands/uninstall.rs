use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{common::app_dir, error::AppError, hooks_path};
use clap::Args;
use tracing::{info, warn};

#[derive(Args, Debug)]
pub struct UninstallArgs {
    #[arg(short, long, help = "Remove ~/.config/goh with all hook files")]
    remove_files: bool,
}

fn should_restore(previous: &Path, installed: Result<PathBuf, AppError>) -> Result<bool, AppError> {
    match installed {
        Ok(installed) => Ok(!hooks_path::is_same_dir(previous, &installed)),
        Err(AppError::HooksPathBinMissing(_)) => Ok(true),
        Err(err) => Err(err),
    }
}

fn unset_hooks_path() -> Result<(), AppError> {
    match hooks_path::unset_global()? {
        true => info!("core.hooksPath removed"),
        false => warn!("core.hooksPath was not set, nothing to restore"),
    }
    Ok(())
}

pub fn command_uninstall(args: &UninstallArgs) -> Result<(), AppError> {
    info!("Uninstalling ...");

    let previous = hooks_path::read_previous()?;
    let restore = match previous.as_deref() {
        Some(path) => should_restore(path, hooks_path::installed_dir())?,
        None => false,
    };

    match previous {
        Some(previous) if restore => {
            hooks_path::set_global(&previous)?;
            hooks_path::clear_previous()?;
            info!("core.hooksPath restored to {}", previous.display());
        }
        Some(_) => {
            hooks_path::clear_previous()?;
            unset_hooks_path()?;
        }
        None => unset_hooks_path()?,
    }

    if args.remove_files {
        let dir = app_dir();
        if dir.exists() {
            fs::remove_dir_all(dir)?;
            info!("Removed app dir: {}", dir.display());
        }
    }

    info!("Uninstall ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_installed_path_is_not_restored() {
        let path = Path::new("C:/goh/bin");

        assert!(!should_restore(path, Ok(PathBuf::from(path))).unwrap());
    }

    #[test]
    fn same_installed_path_with_other_slashes_is_not_restored() {
        assert!(
            !should_restore(Path::new(r"C:\goh\bin"), Ok(PathBuf::from("C:/goh/bin"))).unwrap()
        );
    }

    #[test]
    fn foreign_path_is_restored() {
        assert!(
            should_restore(Path::new("C:/other/hooks"), Ok(PathBuf::from("C:/goh/bin"))).unwrap()
        );
    }

    #[test]
    fn missing_bin_directory_still_restores_previous() {
        let missing = AppError::HooksPathBinMissing(PathBuf::from("C:/goh/bin"));

        assert!(should_restore(Path::new("C:/other/hooks"), Err(missing)).unwrap());
    }
}
