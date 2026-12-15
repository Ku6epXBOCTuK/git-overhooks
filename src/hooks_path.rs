use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde::Deserialize;
use toml_edit::{DocumentMut, Item, Table, value};

use crate::{
    common::{BIN_DIR, CONFIG_FILE, app_dir},
    error::AppError,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HooksPathStatus {
    Healthy,
    Missing,
    Drifted(PathBuf),
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HooksPathFile {
    #[serde(default)]
    pub(crate) previous: Option<String>,
}

pub(crate) fn installed_dir() -> Result<PathBuf, AppError> {
    let dir = app_dir().join(BIN_DIR);
    if !dir.is_dir() {
        return Err(AppError::HooksPathBinMissing(dir));
    }
    Ok(dunce::canonicalize(&dir)?)
}

pub(crate) fn current_global() -> Result<Option<PathBuf>, AppError> {
    let output = Command::new("git")
        .args(["config", "--global", "--get", "core.hooksPath"])
        .output()?;

    match output.status.code() {
        Some(0) => {
            let value = std::str::from_utf8(&output.stdout).map_err(|err| AppError::GitConfig {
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

pub(crate) fn set_global(path: &Path) -> Result<(), AppError> {
    let status = Command::new("git")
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

pub(crate) fn unset_global() -> Result<bool, AppError> {
    let output = Command::new("git")
        .args(["config", "--global", "--unset-all", "core.hooksPath"])
        .output()?;

    match output.status.code() {
        Some(0) => Ok(true),
        Some(5) => Ok(false),
        _ => Err(git_config_error(&output)),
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

pub(crate) fn classify(current: &Path, installed: &Path) -> HooksPathStatus {
    if normalized(current) == normalized(installed) {
        HooksPathStatus::Healthy
    } else {
        HooksPathStatus::Drifted(current.to_path_buf())
    }
}

// NOTE: the config may point to a directory that no longer exists; canonicalize
// fails there, so the lexical path is kept to report the drift instead of
// hiding it behind an IO error.
fn canonical_or_identity(path: PathBuf) -> PathBuf {
    dunce::canonicalize(&path).unwrap_or(path)
}

pub(crate) fn is_same_dir(path: &Path, installed: &Path) -> bool {
    matches!(
        classify(&canonical_or_identity(path.to_path_buf()), installed),
        HooksPathStatus::Healthy
    )
}

pub(crate) fn status(installed: &Path) -> Result<HooksPathStatus, AppError> {
    match current_global()? {
        None => Ok(HooksPathStatus::Missing),
        Some(current) => Ok(classify(&canonical_or_identity(current), installed)),
    }
}

fn config_path() -> PathBuf {
    app_dir().join(CONFIG_FILE)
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

pub(crate) fn save_previous(path: &Path) -> Result<(), AppError> {
    save_previous_at(&config_path(), path)
}

fn save_previous_at(config: &Path, path: &Path) -> Result<(), AppError> {
    let mut document = read_document(config)?.unwrap_or_else(DocumentMut::new);
    let mut section = Table::new();
    section.insert("previous", value(path.to_string_lossy().into_owned()));
    document["hooks_path"] = Item::Table(section);
    fs::write(config, document.to_string())?;
    Ok(())
}

pub(crate) fn read_previous() -> Result<Option<PathBuf>, AppError> {
    read_previous_at(&config_path())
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

pub(crate) fn clear_previous() -> Result<(), AppError> {
    clear_previous_at(&config_path())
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

    fn config_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("goh-path-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("goh.toml");
        let _ = fs::remove_file(&path);
        path
    }

    #[test]
    fn previous_path_round_trip_keeps_other_sections() {
        let config = config_file("round-trip");
        fs::write(&config, "[comments]\nmax_lines = 4\n").unwrap();

        save_previous_at(&config, Path::new("C:/other/hooks")).unwrap();
        assert_eq!(
            read_previous_at(&config).unwrap(),
            Some(PathBuf::from("C:/other/hooks"))
        );

        clear_previous_at(&config).unwrap();
        assert_eq!(read_previous_at(&config).unwrap(), None);
        let text = fs::read_to_string(&config).unwrap();
        assert!(text.contains("max_lines = 4"), "{text}");
        assert!(!text.contains("hooks_path"), "{text}");
        let _ = fs::remove_file(&config);
    }

    #[test]
    fn unreadable_config_is_not_replaced() {
        let dir = std::env::temp_dir().join(format!("goh-path-dir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        assert!(save_previous_at(&dir, Path::new("C:/other/hooks")).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_previous_path_is_absent() {
        let config = config_file("empty");
        fs::write(&config, "[hooks_path]\nprevious = ''\n").unwrap();

        assert_eq!(read_previous_at(&config).unwrap(), None);
        let _ = fs::remove_file(&config);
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
}
