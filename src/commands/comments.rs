use crate::{comments, error::AppError, file_set, git_util::repo_root};
use clap::Args;

#[derive(Args, Debug)]
pub struct CommentsArgs {
    #[command(flatten)]
    pub(super) files: file_set::FileSetArgs,

    #[command(flatten)]
    write: WriteOptions,
}

#[derive(Args, Debug)]
pub struct WriteOptions {
    #[arg(
        long,
        help = "Rewrite files instead of only reporting: normalize keywords and cut long blocks"
    )]
    write: bool,

    #[arg(
        long,
        help = "Allow removing comments that have no keyword (applied together with --write)"
    )]
    remove: bool,
}

pub const LONG_ABOUT: &str = "Enforce comment rules: keyword, length, ascii.";

pub fn help() -> String {
    include_str!("comments_help.txt").replace(
        "{{comments-script}}",
        crate::hooks::Check::Comments.script_name(),
    )
}

pub fn command_comments(args: &CommentsArgs) -> Result<(), AppError> {
    if args.files.mode() == file_set::Mode::Staged && args.write.write {
        return Err(AppError::InvalidArgument(
            "--write cannot be used with --staged: it rewrites working tree files".to_string(),
        ));
    }
    let root = repo_root()?;
    let selection = file_set::collect(&root, args.files.mode())?;
    let report = comments::run(&root, &selection, args.write.write, args.write.remove)?;
    comments::print_report(&report, args.write.write, args.write.remove);

    if report.failed() {
        return Err(AppError::HookFailed(1));
    }

    Ok(())
}
