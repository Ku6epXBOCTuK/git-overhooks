use clap::Args;

use crate::{
    common::AppPaths,
    error::AppError,
    hooks::{runner::run, sources::HookPaths},
};

#[derive(Args, Debug)]
pub(super) struct RunArgs {
    #[arg(help = "Hook name, e.g. pre-commit")]
    pub(crate) hook: String,
    #[arg(
        trailing_var_arg = true,
        allow_hyphen_values = true,
        help = "Arguments passed to hook scripts"
    )]
    pub(crate) args: Vec<String>,
}

pub(super) fn command_run(args: &RunArgs, app: &AppPaths) -> Result<(), AppError> {
    run(&HookPaths::discover(app)?, &args.hook, &args.args, app)
}

pub(super) const LONG_ABOUT: &str =
    "Run the hook steps that git would run, without making a commit.";

pub(super) fn help() -> String {
    format!(
        r"WHEN TO USE
  Debug a hook script or check that the hook chain works. The steps, their
  order, ignore rules and exit codes are the same as in a git hook.

ARGUMENTS
  Everything after the hook name is passed to each script unchanged. Pass the
  commit message path for commit-msg, or the remote and url for pre-push. Use
  '--' before arguments starting with '-', so goh does not read them as its
  own options.

SOURCES
  The following sources run in this order. Missing sources are skipped.
{}
  Built-in checks and actions belong to the global source and need a repository.

HOOKS
  {}

IGNORE
  goh ignore rules apply to built-in checks and actions, as in a git hook.

EXAMPLES
  goh run pre-commit
  goh run pre-commit -vv          # print every step
  goh run commit-msg .git/COMMIT_EDITMSG

EXIT CODE
  0     every step passed
  other the code of the step that failed",
        crate::hooks::sources::help_rows(),
        crate::common::GIT_HOOKS.join(", ")
    )
}
