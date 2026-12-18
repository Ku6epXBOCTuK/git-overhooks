use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::{common::AppPaths, config::read_file, error::AppError};

use super::{Builtin, WILDCARD, expected_with_wildcard};

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HooksFile {
    #[serde(default)]
    disabled: Option<Vec<String>>,
    #[serde(default)]
    repos: Option<BTreeMap<String, Vec<String>>>,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct HooksConfig {
    disabled: Vec<String>,
    repos: BTreeMap<String, Vec<String>>,
}

impl HooksConfig {
    pub(crate) fn load(global: Option<&Path>, project: Option<&Path>) -> Result<Self, AppError> {
        let mut config = Self::default();

        for path in [global, project].into_iter().flatten() {
            if let Some(file) = read_file(path)?
                && let Some(hooks) = file.hooks
            {
                config.apply(hooks, path)?;
            }
        }

        Ok(config)
    }

    pub(crate) fn load_repo(root: &Path, app: &AppPaths) -> Result<Self, AppError> {
        let global = app.dir().join(crate::common::CONFIG_FILE);
        let project = root.join(crate::common::CONFIG_FILE);
        Self::load(Some(&global), Some(&project))
    }

    /// NOTE: the project file wins over the global one per setting: a project
    /// can bring a check back that the global config disables everywhere.
    fn apply(&mut self, file: HooksFile, path: &Path) -> Result<(), AppError> {
        if let Some(disabled) = file.disabled {
            self.disabled = validate(disabled, "hooks.disabled", path)?;
        }

        if let Some(repos) = file.repos {
            for (key, checks) in repos {
                let checks = validate(checks, "hooks.repos", path)?;
                self.repos.insert(key, checks);
            }
        }

        Ok(())
    }

    pub(crate) fn is_disabled(&self, repo: &str, path: &str, builtin: Builtin) -> bool {
        if hits(&self.disabled, builtin) {
            return true;
        }

        self.repos.iter().any(|(pattern, checks)| {
            (crate::ignore::glob_match(pattern, repo) || crate::ignore::glob_match(pattern, path))
                && hits(checks, builtin)
        })
    }
}

fn hits(checks: &[String], builtin: Builtin) -> bool {
    checks
        .iter()
        .any(|item| item == WILDCARD || Builtin::parse(item) == Some(builtin))
}

fn validate(checks: Vec<String>, section: &str, path: &Path) -> Result<Vec<String>, AppError> {
    for item in &checks {
        if item != WILDCARD && Builtin::parse(item).is_none() {
            return Err(AppError::Config {
                path: path.display().to_string(),
                message: format!(
                    "unknown built-in {item:?} in {section}: expected {}",
                    expected_with_wildcard()
                ),
            });
        }
    }

    Ok(checks)
}
