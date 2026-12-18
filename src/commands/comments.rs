use crate::{
    comments,
    common::AppPaths,
    error::{AppError, FailureCode},
    file_set,
    git_util::repo_root,
};
use clap::Args;

#[derive(Args, Debug)]
pub(super) struct CommentsArgs {
    #[command(flatten)]
    pub(super) files: file_set::FileSetArgs,

    #[command(flatten)]
    write: WriteOptions,
}

#[derive(Args, Debug)]
pub(super) struct WriteOptions {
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

impl WriteOptions {
    fn mode(&self) -> comments::Mode {
        match (self.write, self.remove) {
            (false, false) => comments::Mode::Report,
            (false, true) => comments::Mode::PreviewRemove,
            (true, false) => comments::Mode::Rewrite,
            (true, true) => comments::Mode::RewriteRemove,
        }
    }
}

pub(super) const LONG_ABOUT: &str = "Enforce comment rules: keyword, length, ascii.";

pub(super) fn help() -> String {
    let extensions = crate::comments::syntax::extension_groups()
        .into_iter()
        .map(|(marker, extensions)| format_extension_row(marker, &extensions))
        .collect::<String>();
    include_str!("comments_help.txt")
        .replace("{{checked-extensions}}", &extensions)
        .replace(
            "{{comments-script}}",
            crate::hooks::Check::Comments.script_name(),
        )
}

fn format_extension_row(marker: &str, extensions: &[&str]) -> String {
    let prefix = format!("     {marker:<4}");
    let indent = " ".repeat(prefix.len());
    let mut output = String::new();
    let mut line = prefix;
    let mut has_extension = false;

    for extension in extensions {
        if has_extension && line.len() + extension.len() > 92 {
            output.push_str(line.trim_end());
            output.push('\n');
            line.clone_from(&indent);
        }
        line.push_str(extension);
        line.push(' ');
        has_extension = true;
    }

    output.push_str(line.trim_end());
    output.push('\n');
    output
}

pub(super) fn command_comments(args: &CommentsArgs, app: &AppPaths) -> Result<(), AppError> {
    let root = repo_root()?;
    let selection = file_set::collect(&root, args.files.mode(), app)?;
    let mode = args.write.mode();
    let report = comments::run(&root, &selection, mode, app)?;
    comments::print_report(&report, mode);

    if report.failed() {
        return Err(AppError::HookFailed(FailureCode::GENERIC));
    }

    Ok(())
}
