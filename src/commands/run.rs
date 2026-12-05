use clap::Args;

use crate::{
    error::AppError,
    hooks::{runner::run, sources::HookPaths},
};

#[derive(Args, Debug)]
pub struct RunArgs {
    #[arg(help = "Hook name, e.g. pre-commit")]
    pub hook: String,
    #[arg(
        trailing_var_arg = true,
        allow_hyphen_values = true,
        help = "Arguments passed to hook scripts"
    )]
    pub args: Vec<String>,
}

pub fn command_run(args: &RunArgs) -> Result<(), AppError> {
    run(&HookPaths::discover()?, &args.hook, &args.args)
}
