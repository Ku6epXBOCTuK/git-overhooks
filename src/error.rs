use std::path::PathBuf;
use std::process::{ExitCode, Termination};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum AppError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Cannot access {}: {source}", path.display())]
    Access {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("Unknown error: {0}")]
    Unknown(String),

    #[error("{0}")]
    InvalidArgument(String),

    #[error("Home directory not found")]
    HomeNotFound,

    #[error("Internal error")]
    InternalError,

    #[error("git {command} failed: {detail}")]
    GitFailed { command: String, detail: String },

    #[error("Not inside a git repository")]
    NotAGitRepository,

    #[error("Git config error: {detail}")]
    GitConfig { detail: String },

    #[error("core.hooksPath is not set; run `goh install`")]
    HooksPathMissing,

    #[error(
        "core.hooksPath is set to {}, expected {}; run `goh install --force`",
        current.display(),
        expected.display()
    )]
    HooksPathDrift { current: PathBuf, expected: PathBuf },

    #[error("Hooks directory is missing: {}", .0.display())]
    HooksPathBinMissing(PathBuf),

    #[error("sh interpreter not found (install Git for Windows)")]
    ShNotFound,

    #[error("Hook failed with exit code {0}")]
    HookFailed(i32),

    #[error("git commit failed with exit code {0}")]
    CommitFailed(i32),

    #[error("Invalid config file {path}: {message}")]
    Config { path: String, message: String },
}

#[repr(u8)]
pub(crate) enum AppExitCode {
    UnknownError = 1,
    HooksPathDrift = 2,
    HomeNotFound = 10,
    GitError = 11,
    InternalError = 12,
}

impl From<AppError> for AppExitCode {
    fn from(err: AppError) -> Self {
        match err {
            AppError::Io(_)
            | AppError::Access { .. }
            | AppError::Unknown(_)
            | AppError::InvalidArgument(_)
            | AppError::HookFailed(_)
            | AppError::CommitFailed(_)
            | AppError::HooksPathBinMissing(_)
            | AppError::Config { .. } => AppExitCode::UnknownError,
            AppError::HooksPathMissing | AppError::HooksPathDrift { .. } => {
                AppExitCode::HooksPathDrift
            }
            AppError::GitFailed { .. }
            | AppError::GitConfig { .. }
            | AppError::ShNotFound
            | AppError::NotAGitRepository => AppExitCode::GitError,
            AppError::HomeNotFound => AppExitCode::HomeNotFound,
            AppError::InternalError => AppExitCode::InternalError,
        }
    }
}

impl From<AppExitCode> for ExitCode {
    fn from(code: AppExitCode) -> Self {
        ExitCode::from(code as u8)
    }
}

impl From<AppError> for ExitCode {
    fn from(err: AppError) -> Self {
        AppExitCode::from(err).into()
    }
}

pub struct Exit(pub Result<(), AppError>);

impl From<Result<(), AppError>> for Exit {
    fn from(result: Result<(), AppError>) -> Self {
        Self(result)
    }
}

fn propagate_code(code: i32) -> ExitCode {
    let code = if code < 0 {
        0
    } else {
        u8::try_from(code).unwrap_or(u8::MAX)
    };
    ExitCode::from(code)
}

impl Termination for Exit {
    fn report(self) -> ExitCode {
        match self.0 {
            Ok(()) => ExitCode::SUCCESS,
            Err(AppError::HookFailed(code) | AppError::CommitFailed(code)) => propagate_code(code),
            Err(err @ (AppError::HooksPathMissing | AppError::HooksPathDrift { .. })) => {
                eprintln!("{err}");
                ExitCode::from(AppExitCode::HooksPathDrift)
            }
            Err(err) => {
                eprintln!("Error: {err}");
                ExitCode::from(err)
            }
        }
    }
}
