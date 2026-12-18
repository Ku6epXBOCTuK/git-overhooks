use std::path::Path;

use crate::{common::AppPaths, error::AppError};

pub(crate) mod runner;
pub(crate) mod sources;

pub(crate) const WILDCARD: &str = "*";

macro_rules! checks {
    ($($variant:ident {
        name: $name:literal,
        script: $script:literal,
        hook: $hook:literal,
        description: $description:literal,
        run: $run:path,
    }),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Check {
            $( $variant ),+
        }

        impl Check {
            pub(crate) const COUNT: usize = [$( stringify!($variant) ),+].len();
            #[cfg(test)]
            pub(crate) const ALL: [Self; Self::COUNT] = [$( Self::$variant ),+];

            pub(crate) const fn name(self) -> &'static str {
                match self {
                    $( Self::$variant => $name ),+
                }
            }

            pub(crate) const fn script_name(self) -> &'static str {
                match self {
                    $( Self::$variant => $script ),+
                }
            }

            pub(crate) const fn hook_name(self) -> &'static str {
                match self {
                    $( Self::$variant => $hook ),+
                }
            }

            pub(crate) const fn description(self) -> &'static str {
                match self {
                    $( Self::$variant => $description ),+
                }
            }

            pub(crate) fn run(
                self,
                root: &Path,
                app: &AppPaths,
            ) -> Result<(), AppError> {
                match self {
                    $( Self::$variant => $run(root, app) ),+
                }
            }
        }
    };
}

checks! {
    Format {
        name: "format",
        script: "00-format.sh",
        hook: "pre-commit",
        description: "the formatter",
        run: crate::format::hook,
    },
    Comments {
        name: "comments",
        script: "01-comments.sh",
        hook: "pre-commit",
        description: "comment rules",
        run: crate::comments::hook,
    },
    Ascii {
        name: "ascii",
        script: "02-ascii.sh",
        hook: "pre-commit",
        description: "ascii test names and messages",
        run: crate::ascii::hook,
    },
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
        Self::Check(Check::Format),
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
mod keys;

#[cfg(test)]
mod tests;

pub(crate) use config::{HooksConfig, HooksFile};
pub(crate) use keys::{folder_key, normalize_key, path_key, repo_key};

#[cfg(test)]
use keys::normalize_remote;
