use std::path::Path;

use serde::Deserialize;

use crate::{
    comments::config::CommentsFile, error::AppError, hooks::HooksFile, hooks_path::HooksPathFile,
    tracker::TrackerFile,
};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileConfig {
    pub(crate) comments: Option<CommentsFile>,
    pub(crate) hooks: Option<HooksFile>,
    pub(crate) hooks_path: Option<HooksPathFile>,
    pub(crate) tracker: Option<TrackerFile>,
}

// NOTE: an unknown key or a broken file is a mistake in the config, so the
// run stops instead of silently checking files with the defaults.
pub(crate) fn read_file(path: &Path) -> Result<Option<FileConfig>, AppError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };

    let file: FileConfig = toml::from_str(&text).map_err(|err| AppError::Config {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;

    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_config_is_an_error() {
        let dir = std::env::temp_dir().join(format!("goh-config-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert!(read_file(&dir).is_err());
        assert!(read_file(&dir.join("missing.toml")).unwrap().is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_tracker_key_is_an_error() {
        let path = std::env::temp_dir().join(format!("goh-config-unknown-{}", std::process::id()));
        std::fs::write(&path, "[tracker]\nurls = \"http://127.0.0.1:1/api/hook\"\n").unwrap();

        let error = read_file(&path).unwrap_err();
        assert!(error.to_string().contains("urls"), "{error}");

        let _ = std::fs::remove_file(&path);
    }
}
