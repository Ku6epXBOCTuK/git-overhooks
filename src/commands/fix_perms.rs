use std::path::PathBuf;

use clap::Args;

#[cfg(unix)]
use crate::error::AppError;

#[cfg(not(unix))]
use crate::common::warn_user;
#[cfg(unix)]
use crate::common::{AppPaths, BIN_DIR, HOOKS_DIR};
#[cfg(unix)]
use std::path::Path;

#[derive(Args, Debug)]
pub(super) struct FixPermsArgs {
    #[arg(
        value_name = "PATH",
        help = "Directory with scripts (default: ~/.config/goh/bin and hooks.d)"
    )]
    pub(crate) path: Option<PathBuf>,
}

#[cfg(unix)]
fn roots_for(base: &Path, path: Option<&Path>) -> Vec<PathBuf> {
    match path {
        Some(path) => vec![path.to_path_buf()],
        None => [base.join(BIN_DIR), base.join(HOOKS_DIR)]
            .into_iter()
            .filter(|dir| dir.is_dir())
            .collect(),
    }
}

#[cfg(not(unix))]
pub(super) fn command_fix_perms(_args: &FixPermsArgs) {
    warn_user("executable permissions are not required on Windows");
}

#[cfg(unix)]
pub(crate) fn command_fix_perms(args: &FixPermsArgs, app: &AppPaths) -> Result<(), AppError> {
    use tracing::info;

    let mut changed = 0;

    for root in roots_for(app.dir(), args.path.as_deref()) {
        changed += crate::permissions::add_exec_bits(&root)?;
    }

    info!("Fixed executable bit on {changed} scripts");
    Ok(())
}

pub(super) const LONG_ABOUT: &str = "Recursively add the executable bit to hook scripts on Unix.";

pub(super) const AFTER_LONG_HELP: &str = r"PATHS
  no PATH:  ~/.config/goh/bin and ~/.config/goh/hooks.d (the scripts goh runs)
  PATH:     every regular file below PATH, for example .git-overhooks,
            .husky, .git-hooks or .git/hooks

  Symlinks are not followed. Existing read and write bits are kept.

WINDOWS
  Executable permissions are not used: goh prints a hint and changes nothing.

EXIT CODE
  0  permissions are set, or the platform is Windows
  1  a file could not be accessed";

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;

    fn temp(name: &str) -> std::io::Result<PathBuf> {
        let dir = std::env::temp_dir().join(format!("goh-fix-perms-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    #[test]
    fn default_roots_are_the_directories_goh_runs() {
        let base = temp("roots").unwrap();
        fs::create_dir_all(base.join(BIN_DIR)).unwrap();
        fs::create_dir_all(base.join(HOOKS_DIR).join("pre-commit.d")).unwrap();
        fs::write(base.join("goh.toml"), "").unwrap();

        assert_eq!(
            roots_for(&base, None),
            vec![base.join(BIN_DIR), base.join(HOOKS_DIR)]
        );
        assert_eq!(
            roots_for(&base, Some(Path::new("other/hooks"))),
            vec![PathBuf::from("other/hooks")]
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn missing_default_roots_are_skipped() {
        let base = temp("empty").unwrap();
        assert_eq!(roots_for(&base, None), Vec::<PathBuf>::new());
        let _ = fs::remove_dir_all(&base);
    }
}
