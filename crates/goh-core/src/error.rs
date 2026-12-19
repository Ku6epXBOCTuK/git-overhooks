use std::path::PathBuf;

use thiserror::Error;

#[derive(Error, Debug)]
#[non_exhaustive]
pub enum Error {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Cannot access {}: {source}", path.display())]
    Access {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("Home directory not found")]
    HomeNotFound,

    #[error("git {command} failed: {detail}")]
    GitFailed { command: String, detail: String },

    #[error("Not inside a git repository")]
    NotAGitRepository,

    #[error("Invalid config file {path}: {message}")]
    Config { path: String, message: String },
}
