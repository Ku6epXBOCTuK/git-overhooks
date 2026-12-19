pub mod config;
pub mod file_set;
pub mod git_util;
pub mod ignore;
pub mod language;
pub mod scan;

mod error;
mod walk;

pub use error::Error;
pub use ignore::DEFAULT_IGNORE;
pub use language::Language;

use std::path::{Path, PathBuf};

pub const CONFIG_FILE: &str = "goh.toml";
pub const IGNORE_FILE: &str = ".gohignore";

#[derive(Debug, Clone)]
pub struct AppPaths {
    dir: PathBuf,
}

impl AppPaths {
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// # Errors
    /// Returns [`Error::HomeNotFound`] when the home directory is missing.
    pub fn discover() -> Result<Self, Error> {
        let home = dirs::home_dir().ok_or(Error::HomeNotFound)?;
        Ok(Self::new(home.join(".config").join("goh")))
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

#[cfg(test)]
pub(crate) fn test_app(name: &str) -> AppPaths {
    AppPaths::new(std::env::temp_dir().join(format!("goh-test-app-{name}-{}", std::process::id())))
}
