use std::fmt;
use std::num::NonZeroU8;
use std::path::PathBuf;
use std::process::{ExitCode, ExitStatus, Termination};
use thiserror::Error;

#[derive(Error, Debug)]
pub(crate) enum AppError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Cannot access {}: {source}", path.display())]
    Access {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error(transparent)]
    Core(#[from] goh_core::Error),

    #[error("Unknown error: {0}")]
    Unknown(String),

    #[error("{0}")]
    InvalidArgument(String),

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
    HookFailed(FailureCode),

    #[error("git commit failed with exit code {0}")]
    CommitFailed(FailureCode),

    #[error("alias command failed with exit code {0}")]
    AliasFailed(FailureCode),

    #[error("Invalid config file {path}: {message}")]
    Config { path: String, message: String },

    #[error("tracker {url}: {detail}")]
    Tracker { url: String, detail: String },
}

#[repr(u8)]
pub(crate) enum AppExitCode {
    UnknownError = 1,
    HooksPathDrift = 2,
    HomeNotFound = 10,
    GitError = 11,
}

impl From<AppExitCode> for ExitCode {
    fn from(code: AppExitCode) -> Self {
        ExitCode::from(code as u8)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FailureCode(NonZeroU8);

impl FailureCode {
    pub(crate) const GENERIC: Self = Self(NonZeroU8::MIN);

    pub(crate) fn from_status(status: ExitStatus) -> Self {
        Self::from_code(status.code())
    }

    fn from_code(code: Option<i32>) -> Self {
        let code = code.map_or(1, |code| u8::try_from(code).unwrap_or(u8::MAX));
        Self(NonZeroU8::new(code).unwrap_or(Self::GENERIC.0))
    }

    pub(crate) fn get(self) -> u8 {
        self.0.get()
    }
}

impl fmt::Display for FailureCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl From<FailureCode> for ExitCode {
    fn from(code: FailureCode) -> Self {
        ExitCode::from(code.get())
    }
}

impl AppError {
    fn exit_code(&self) -> ExitCode {
        match self {
            Self::HookFailed(code) | Self::CommitFailed(code) | Self::AliasFailed(code) => {
                ExitCode::from(*code)
            }
            Self::HooksPathMissing | Self::HooksPathDrift { .. } => {
                ExitCode::from(AppExitCode::HooksPathDrift)
            }
            Self::GitConfig { .. } | Self::ShNotFound => ExitCode::from(AppExitCode::GitError),
            Self::Core(err) => match err {
                goh_core::Error::HomeNotFound => ExitCode::from(AppExitCode::HomeNotFound),
                goh_core::Error::GitFailed { .. } | goh_core::Error::NotAGitRepository => {
                    ExitCode::from(AppExitCode::GitError)
                }
                _ => ExitCode::from(AppExitCode::UnknownError),
            },
            Self::Io(_)
            | Self::Access { .. }
            | Self::Unknown(_)
            | Self::InvalidArgument(_)
            | Self::HooksPathBinMissing(_)
            | Self::Config { .. }
            | Self::Tracker { .. } => ExitCode::from(AppExitCode::UnknownError),
        }
    }
}

pub(crate) struct Exit(pub Result<(), AppError>);

impl From<Result<(), AppError>> for Exit {
    fn from(result: Result<(), AppError>) -> Self {
        Self(result)
    }
}

impl Termination for Exit {
    fn report(self) -> ExitCode {
        match self.0 {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                match &err {
                    AppError::HookFailed(_)
                    | AppError::CommitFailed(_)
                    | AppError::AliasFailed(_) => {}
                    AppError::HooksPathMissing | AppError::HooksPathDrift { .. } => {
                        eprintln!("{err}");
                    }
                    _ => eprintln!("Error: {err}"),
                }

                err.exit_code()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_code_is_never_zero() {
        for code in [None, Some(0), Some(-1), Some(300)] {
            assert_ne!(FailureCode::from_code(code).get(), 0, "{code:?}");
        }
    }

    #[test]
    fn failure_code_keeps_valid_status() {
        assert_eq!(FailureCode::from_code(Some(7)).get(), 7);
        assert_eq!(FailureCode::from_code(Some(300)).get(), u8::MAX);
        assert_eq!(FailureCode::from_code(None).get(), 1);
    }
}
