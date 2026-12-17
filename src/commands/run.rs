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
