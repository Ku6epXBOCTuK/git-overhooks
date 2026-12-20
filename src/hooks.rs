use std::path::Path;

use crate::{
    common::AppPaths,
    error::{AppError, FailureCode},
};

pub(crate) mod runner;
pub(crate) mod sources;

pub(crate) const WILDCARD: &str = "*";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Check {
    Comments,
    Ascii,
}

impl Check {
    pub(crate) const COUNT: usize = 2;

    #[cfg(test)]
    pub(crate) const ALL: [Self; Self::COUNT] = [Self::Comments, Self::Ascii];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Comments => goh_comments::NAME,
            Self::Ascii => goh_ascii::NAME,
        }
    }

    pub(crate) const fn script_name(self) -> &'static str {
        match self {
            Self::Comments => goh_comments::SCRIPT_NAME,
            Self::Ascii => goh_ascii::SCRIPT_NAME,
        }
    }

    pub(crate) const fn hook_name(self) -> &'static str {
        match self {
            Self::Comments => goh_comments::HOOK_NAME,
            Self::Ascii => goh_ascii::HOOK_NAME,
        }
    }

    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::Comments => goh_comments::DESCRIPTION,
            Self::Ascii => goh_ascii::DESCRIPTION,
        }
    }

    fn run(self, root: &Path, app: &AppPaths) -> Result<(), AppError> {
        match self {
            Self::Comments => {
                let selection =
                    goh_core::file_set::collect(root, goh_core::file_set::Mode::Staged, app)?;
                let report =
                    goh_comments::check(root, &selection, goh_comments::Remove::Keep, app)?;
                goh_comments::print_report(&report);

                if report.failed() {
                    return Err(AppError::HookFailed(FailureCode::GENERIC));
                }
            }
            Self::Ascii => {
                let selection =
                    goh_core::file_set::collect(root, goh_core::file_set::Mode::Staged, app)?;
                let report = goh_ascii::scan(root, &selection)?;
                goh_ascii::print_report(&report);

                if report.failed() {
                    return Err(AppError::HookFailed(FailureCode::GENERIC));
                }
            }
        }

        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Tasks,
}

impl Action {
    pub(crate) const COUNT: usize = 1;

    #[cfg(test)]
    pub(crate) const ALL: [Self; Self::COUNT] = [Self::Tasks];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Tasks => "tasks",
        }
    }

    pub(crate) const fn script_name(self) -> &'static str {
        match self {
            Self::Tasks => "03-tasks.sh",
        }
    }

    pub(crate) const fn hook_name(self) -> &'static str {
        match self {
            Self::Tasks => "post-commit",
        }
    }

    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::Tasks => "close tracker tasks from commit messages",
        }
    }

    pub(crate) fn run(self, root: &Path, app: &AppPaths) -> Result<(), AppError> {
        match self {
            Self::Tasks => crate::tracker::run(root, app),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Builtin {
    Check(Check),
    Action(Action),
}

impl Builtin {
    pub(crate) const ALL: [Self; Check::COUNT + Action::COUNT] = [
        Self::Check(Check::Comments),
        Self::Check(Check::Ascii),
        Self::Action(Action::Tasks),
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Check(check) => check.name(),
            Self::Action(action) => action.name(),
        }
    }

    pub(crate) const fn script_name(self) -> &'static str {
        match self {
            Self::Check(check) => check.script_name(),
            Self::Action(action) => action.script_name(),
        }
    }

    pub(crate) const fn hook_name(self) -> &'static str {
        match self {
            Self::Check(check) => check.hook_name(),
            Self::Action(action) => action.hook_name(),
        }
    }

    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::Check(check) => check.description(),
            Self::Action(action) => action.description(),
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|builtin| builtin.name() == name.as_str())
    }

    pub(crate) fn from_script(file_name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|builtin| builtin.script_name() == file_name)
    }
}

impl From<Check> for Builtin {
    fn from(check: Check) -> Self {
        Self::Check(check)
    }
}

impl From<Action> for Builtin {
    fn from(action: Action) -> Self {
        Self::Action(action)
    }
}

pub(crate) fn expected() -> String {
    Builtin::ALL
        .iter()
        .map(|builtin| builtin.name())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn expected_with_wildcard() -> String {
    format!("{} or {}", expected(), WILDCARD)
}

pub(crate) fn help_rows() -> String {
    let width = Builtin::ALL
        .iter()
        .map(|builtin| builtin.name().len())
        .max()
        .unwrap_or(0)
        + 2;

    Builtin::ALL
        .iter()
        .map(|builtin| {
            format!(
                "  {:<width$}{}, {}, {}",
                builtin.name(),
                builtin.description(),
                builtin.hook_name(),
                builtin.script_name()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

mod config;

#[cfg(test)]
mod tests;

pub(crate) use crate::repo_key::{folder_key, normalize_key, path_key, repo_key};
pub(crate) use config::HooksConfig;

#[cfg(test)]
use crate::repo_key::normalize_remote;
