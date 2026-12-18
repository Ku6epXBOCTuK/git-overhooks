use clap::{Args, ValueEnum};

use crate::{
    conventional,
    error::{AppError, FailureCode},
    git_util::{RepoPaths, git_status},
};

#[derive(ValueEnum, Clone, Copy, Debug)]
pub(super) enum CommitType {
    Build,
    Chore,
    Ci,
    Docs,
    Feat,
    Fix,
    Perf,
    Refactor,
    Revert,
    Style,
    Test,
}

impl CommitType {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Chore => "chore",
            Self::Ci => "ci",
            Self::Docs => "docs",
            Self::Feat => "feat",
            Self::Fix => "fix",
            Self::Perf => "perf",
            Self::Refactor => "refactor",
            Self::Revert => "revert",
            Self::Style => "style",
            Self::Test => "test",
        }
    }
}

#[derive(Args, Debug)]
pub(super) struct CommitArgs {
    #[arg(value_name = "TYPE", help = "Conventional commit type")]
    pub(crate) commit_type: CommitType,
    #[arg(value_name = "MESSAGE", help = "Commit subject, one line")]
    pub(crate) message: String,
    #[arg(value_name = "SCOPE", help = "Optional scope, e.g. parser")]
    pub(crate) scope: Option<String>,
    #[arg(long, help = "Amend the previous commit")]
    pub(crate) amend: bool,
    #[arg(long, help = "Do not open an editor for the commit message")]
    pub(crate) no_edit: bool,
}

pub(super) fn command_commit(args: &CommitArgs) -> Result<(), AppError> {
    let subject = conventional::subject(
        args.commit_type.as_str(),
        &args.message,
        args.scope.as_deref(),
    )?;
    let paths = RepoPaths::discover()?;

    let mut git_args = vec!["commit"];
    if args.amend {
        git_args.push("--amend");
    }
    if args.no_edit {
        git_args.push("--no-edit");
    }
    git_args.extend(["-m", &subject]);

    let status = git_status(&paths.root, &git_args)?;
    if !status.success() {
        return Err(AppError::CommitFailed(FailureCode::from_status(status)));
    }
    Ok(())
}

pub(super) const LONG_ABOUT: &str = "Build a conventional header and call git commit.";

pub(super) const AFTER_LONG_HELP: &str = r#"ARGUMENTS
  TYPE     one of the conventional types listed above
  MESSAGE  commit subject, one line
  SCOPE    optional scope, for example parser

OPTIONS
  --amend     replace the previous commit with this one
  --no-edit   pass --no-edit to git; MESSAGE is still the commit subject

EXAMPLES
  goh commit docs "meant"       docs: meant
  goh commit fix "bug" parser   fix(parser): bug
  goh commit fix "bug" --amend --no-edit

HOOKS
  git commit runs the configured hooks, including the ones goh installs.
  A failing hook aborts the commit and the command returns its exit code.

EXIT CODE
  0  the commit was created
  other  git failed or a hook rejected the commit"#;
