use std::path::Path;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Section {
    Aliases,
    Comments,
    Hooks,
    HooksPath,
    Tracker,
}

impl Section {
    const fn key(self) -> &'static str {
        match self {
            Self::Aliases => "aliases",
            Self::Comments => "comments",
            Self::Hooks => "hooks",
            Self::HooksPath => "hooks_path",
            Self::Tracker => "tracker",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileSections {
    #[serde(default)]
    aliases: Option<toml::Value>,
    #[serde(default)]
    comments: Option<toml::Value>,
    #[serde(default)]
    hooks: Option<toml::Value>,
    #[serde(default)]
    hooks_path: Option<toml::Value>,
    #[serde(default)]
    tracker: Option<toml::Value>,
}

// NOTE: an unknown key or a broken file is a mistake in the config, so the
// run stops instead of silently checking files with the defaults.

/// # Errors
/// Returns [`Error`] when the config cannot be read, parsed or validated.
pub fn read_section<T: DeserializeOwned>(
    path: &Path,
    section: Section,
) -> Result<Option<T>, Error> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };

    let file: FileSections = toml::from_str(&text).map_err(|err| Error::Config {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    let value = match section {
        Section::Aliases => file.aliases,
        Section::Comments => file.comments,
        Section::Hooks => file.hooks,
        Section::HooksPath => file.hooks_path,
        Section::Tracker => file.tracker,
    };
    let Some(value) = value else {
        return Ok(None);
    };
    value
        .try_into()
        .map(Some)
        .map_err(|err: toml::de::Error| Error::Config {
            path: format!("{} [{}]", path.display(), section.key()),
            message: err.to_string(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Probe {
        known: Option<String>,
    }

    #[test]
    fn unreadable_config_is_an_error() {
        let dir = std::env::temp_dir().join(format!("goh-config-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert!(read_section::<toml::Value>(&dir, Section::Hooks).is_err());
        assert!(
            read_section::<toml::Value>(&dir.join("missing.toml"), Section::Hooks)
                .unwrap()
                .is_none()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_top_level_key_is_an_error() {
        let path = std::env::temp_dir().join(format!("goh-config-unknown-{}", std::process::id()));
        std::fs::write(&path, "[tracker]\nurls = \"x\"\n").unwrap();

        let error = read_section::<Probe>(&path, Section::Tracker).unwrap_err();
        assert!(error.to_string().contains("unknown field"), "{error}");

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn reads_a_known_section() {
        let path = std::env::temp_dir().join(format!("goh-config-known-{}", std::process::id()));
        std::fs::write(&path, "[hooks]\nknown = \"x\"\n").unwrap();

        let probe = read_section::<Probe>(&path, Section::Hooks)
            .unwrap()
            .unwrap();
        assert_eq!(probe.known.as_deref(), Some("x"));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn unknown_section_key_is_an_error() {
        let path = std::env::temp_dir().join(format!("goh-config-section-{}", std::process::id()));
        std::fs::write(&path, "[hooks]\nunknown = 1\n").unwrap();

        let error = read_section::<Probe>(&path, Section::Hooks).unwrap_err();
        assert!(error.to_string().contains("unknown"), "{error}");

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn reads_aliases_section() {
        let path = std::env::temp_dir().join(format!("goh-config-aliases-{}", std::process::id()));
        std::fs::write(
            &path,
            "[aliases]\ncomments = \"goh-comments\"\nfix = \"goh commit fix\"\n",
        )
        .unwrap();

        let aliases =
            read_section::<std::collections::BTreeMap<String, String>>(&path, Section::Aliases)
                .unwrap()
                .unwrap();
        assert_eq!(aliases["comments"], "goh-comments");
        assert_eq!(aliases["fix"], "goh commit fix");

        let _ = std::fs::remove_file(&path);
    }
}
