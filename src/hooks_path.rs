use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde::Deserialize;
use toml_edit::{DocumentMut, Item, Table, value};

use crate::{
    common::{AppPaths, BIN_DIR, CONFIG_FILE},
    error::AppError,
};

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

#[derive(Debug, Default)]
struct GitConfig {
    global: Option<PathBuf>,
}

impl GitConfig {
    fn command(&self) -> Command {
        let mut command = Command::new("git");
        if let Some(path) = &self.global {
            command.env("GIT_CONFIG_GLOBAL", path);
        }
        command
    }

    fn current_global(&self) -> Result<Option<PathBuf>, AppError> {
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

    fn set_global(&self, path: &Path) -> Result<(), AppError> {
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

    fn unset_global(&self) -> Result<bool, AppError> {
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

    fn status(&self, managed: &Path) -> Result<HooksPathStatus, AppError> {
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

fn read_document(path: &Path) -> Result<Option<DocumentMut>, AppError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };

    text.parse::<DocumentMut>()
        .map(Some)
        .map_err(|err| AppError::Config {
            path: path.display().to_string(),
            message: err.to_string(),
        })
}

fn save_previous_at(config: &Path, path: &Path) -> Result<(), AppError> {
    let mut document = read_document(config)?.unwrap_or_else(DocumentMut::new);
    let mut section = Table::new();
    section.insert("previous", value(path.to_string_lossy().into_owned()));
    document["hooks_path"] = Item::Table(section);
    fs::write(config, document.to_string())?;
    Ok(())
}

fn read_previous_at(config: &Path) -> Result<Option<PathBuf>, AppError> {
    let Some(file) = crate::comments::config::read_file(config)? else {
        return Ok(None);
    };

    let Some(previous) = file
        .hooks_path
        .and_then(|section| section.previous)
        .filter(|previous| !previous.trim().is_empty())
    else {
        return Ok(None);
    };

    Ok(Some(PathBuf::from(previous)))
}

fn clear_previous_at(config: &Path) -> Result<(), AppError> {
    let Some(mut document) = read_document(config)? else {
        return Ok(());
    };

    if let Some(table) = document
        .get_mut("hooks_path")
        .and_then(|item| item.as_table_mut())
    {
        table.remove("previous");
        if table.iter().next().is_none() {
            document.as_table_mut().remove("hooks_path");
        }
        fs::write(config, document.to_string())?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestEnv {
        dir: PathBuf,
        managed: PathBuf,
        config: PathBuf,
        git: GitConfig,
    }

    impl TestEnv {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("goh-hooks-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let managed = dir.join("bin");
            let config = dir.join("goh.toml");
            let git = GitConfig {
                global: Some(dir.join("gitconfig")),
            };
            Self {
                dir,
                managed,
                config,
                git,
            }
        }

        fn manage(&self) {
            fs::create_dir_all(&self.managed).unwrap();
            self.git.set_global(&self.managed).unwrap();
        }

        fn install(&self, mode: InstallMode) -> Result<InstallOutcome, AppError> {
            install_global_at(&self.managed, &self.config, &self.git, mode)
        }

        fn uninstall(&self) -> Result<UninstallOutcome, AppError> {
            uninstall_global_at(&self.managed, &self.config, &self.git)
        }
    }

    impl Drop for TestEnv {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn assert_same_dir(left: &Path, right: &Path) {
        assert!(
            same_dir(left, right),
            "expected {} to match {}",
            left.display(),
            right.display()
        );
    }

    #[test]
    fn previous_path_round_trip_keeps_other_sections() {
        let env = TestEnv::new("round-trip");
        fs::write(&env.config, "[comments]\nmax_lines = 4\n").unwrap();

        save_previous_at(&env.config, Path::new("C:/other/hooks")).unwrap();
        assert_eq!(
            read_previous_at(&env.config).unwrap(),
            Some(PathBuf::from("C:/other/hooks"))
        );

        clear_previous_at(&env.config).unwrap();
        assert_eq!(read_previous_at(&env.config).unwrap(), None);
        let text = fs::read_to_string(&env.config).unwrap();
        assert!(text.contains("max_lines = 4"), "{text}");
        assert!(!text.contains("hooks_path"), "{text}");
    }

    #[test]
    fn unreadable_config_is_not_replaced() {
        let env = TestEnv::new("unreadable");

        assert!(save_previous_at(&env.dir, Path::new("C:/other/hooks")).is_err());
    }

    #[test]
    fn empty_previous_path_is_absent() {
        let env = TestEnv::new("empty");
        fs::write(&env.config, "[hooks_path]\nprevious = ''\n").unwrap();

        assert_eq!(read_previous_at(&env.config).unwrap(), None);
    }

    #[test]
    fn classify_accepts_different_slashes() {
        assert_eq!(
            classify(
                Path::new(r"C:\Users\goh\bin"),
                Path::new("C:/Users/goh/bin")
            ),
            HooksPathStatus::Healthy
        );
    }

    #[test]
    fn classify_ignores_trailing_slash() {
        assert_eq!(
            classify(
                Path::new("/home/goh/.config/goh/bin/"),
                Path::new("/home/goh/.config/goh/bin")
            ),
            HooksPathStatus::Healthy
        );
    }

    #[test]
    fn classify_reports_other_path_as_drift() {
        let other = Path::new("/tmp/other");
        assert_eq!(
            classify(other, Path::new("/home/goh/.config/goh/bin")),
            HooksPathStatus::Drifted(other.to_path_buf())
        );
    }

    #[test]
    fn uninstall_leaves_foreign_path_without_previous() {
        let env = TestEnv::new("foreign-no-previous");
        let foreign = env.dir.join("my-hooks");
        env.git.set_global(&foreign).unwrap();

        let outcome = env.uninstall().unwrap();

        let UninstallOutcome::Foreign(current) = outcome else {
            panic!("expected foreign outcome, got {outcome:?}");
        };
        assert_same_dir(&current, &foreign);
        assert_same_dir(&env.git.current_global().unwrap().unwrap(), &foreign);
    }

    #[test]
    fn uninstall_leaves_foreign_path_with_previous() {
        let env = TestEnv::new("foreign-previous");
        let previous = env.dir.join("old-hooks");
        let foreign = env.dir.join("my-hooks");
        save_previous_at(&env.config, &previous).unwrap();
        env.git.set_global(&foreign).unwrap();

        let outcome = env.uninstall().unwrap();

        let UninstallOutcome::Foreign(current) = outcome else {
            panic!("expected foreign outcome, got {outcome:?}");
        };
        assert_same_dir(&current, &foreign);
        assert_same_dir(&env.git.current_global().unwrap().unwrap(), &foreign);
        assert_eq!(read_previous_at(&env.config).unwrap(), None);
    }

    #[test]
    fn uninstall_removes_managed_path_without_previous() {
        let env = TestEnv::new("remove-no-previous");
        env.manage();

        let outcome = env.uninstall().unwrap();

        assert_eq!(outcome, UninstallOutcome::Removed);
        assert_eq!(env.git.current_global().unwrap(), None);
    }

    #[test]
    fn uninstall_restores_previous_for_managed_path() {
        let env = TestEnv::new("restore");
        let previous = env.dir.join("old-hooks");
        save_previous_at(&env.config, &previous).unwrap();
        env.manage();

        let outcome = env.uninstall().unwrap();

        let UninstallOutcome::Restored(restored) = outcome else {
            panic!("expected restored outcome, got {outcome:?}");
        };
        assert_same_dir(&restored, &previous);
        assert_same_dir(&env.git.current_global().unwrap().unwrap(), &previous);
        assert_eq!(read_previous_at(&env.config).unwrap(), None);
    }

    #[test]
    fn uninstall_removes_managed_path_when_previous_is_managed() {
        let env = TestEnv::new("previous-managed");
        save_previous_at(&env.config, &env.managed).unwrap();
        env.manage();

        let outcome = env.uninstall().unwrap();

        assert_eq!(outcome, UninstallOutcome::Removed);
        assert_eq!(env.git.current_global().unwrap(), None);
        assert_eq!(read_previous_at(&env.config).unwrap(), None);
    }

    #[test]
    fn uninstall_clears_previous_when_path_is_missing() {
        let env = TestEnv::new("missing");
        save_previous_at(&env.config, &env.dir.join("old-hooks")).unwrap();

        let outcome = env.uninstall().unwrap();

        assert_eq!(outcome, UninstallOutcome::NotSet);
        assert_eq!(env.git.current_global().unwrap(), None);
        assert_eq!(read_previous_at(&env.config).unwrap(), None);
    }

    #[test]
    fn uninstall_recognizes_managed_path_without_bin_directory() {
        let env = TestEnv::new("bin-missing");
        env.git.set_global(&env.managed).unwrap();

        let outcome = env.uninstall().unwrap();

        assert_eq!(outcome, UninstallOutcome::Removed);
        assert_eq!(env.git.current_global().unwrap(), None);
    }

    #[test]
    fn install_records_previous_when_overwriting_foreign_path() {
        let env = TestEnv::new("overwrite");
        let foreign = env.dir.join("my-hooks");
        env.git.set_global(&foreign).unwrap();

        let outcome = env.install(InstallMode::Overwrite).unwrap();

        let InstallOutcome::Replaced(replaced) = outcome else {
            panic!("expected replaced outcome, got {outcome:?}");
        };
        assert_same_dir(&replaced, &foreign);
        assert_same_dir(&env.git.current_global().unwrap().unwrap(), &env.managed);
        let previous = read_previous_at(&env.config).unwrap().unwrap();
        assert_same_dir(&previous, &foreign);
    }

    #[test]
    fn install_clears_stale_previous_when_setting_missing_path() {
        let env = TestEnv::new("set-missing");
        save_previous_at(&env.config, &env.dir.join("old-hooks")).unwrap();

        let outcome = env.install(InstallMode::KeepExisting).unwrap();

        assert_eq!(outcome, InstallOutcome::Set);
        assert_same_dir(&env.git.current_global().unwrap().unwrap(), &env.managed);
        assert_eq!(read_previous_at(&env.config).unwrap(), None);
    }

    #[test]
    fn install_keeps_previous_when_path_is_already_managed() {
        let env = TestEnv::new("already-managed");
        let previous = env.dir.join("old-hooks");
        save_previous_at(&env.config, &previous).unwrap();
        env.manage();

        let outcome = env.install(InstallMode::KeepExisting).unwrap();

        assert_eq!(outcome, InstallOutcome::AlreadyManaged);
        assert_same_dir(&env.git.current_global().unwrap().unwrap(), &env.managed);
        let saved = read_previous_at(&env.config).unwrap().unwrap();
        assert_same_dir(&saved, &previous);
    }

    #[test]
    fn install_without_overwrite_rejects_foreign_path() {
        let env = TestEnv::new("drift");
        let previous = env.dir.join("old-hooks");
        let foreign = env.dir.join("my-hooks");
        save_previous_at(&env.config, &previous).unwrap();
        env.git.set_global(&foreign).unwrap();

        let err = env.install(InstallMode::KeepExisting).unwrap_err();

        let AppError::HooksPathDrift { current, expected } = err else {
            panic!("expected drift error, got {err:?}");
        };
        assert_same_dir(&current, &foreign);
        assert_same_dir(&expected, &env.managed);
        assert_same_dir(&env.git.current_global().unwrap().unwrap(), &foreign);
        let saved = read_previous_at(&env.config).unwrap().unwrap();
        assert_same_dir(&saved, &previous);
    }
}
