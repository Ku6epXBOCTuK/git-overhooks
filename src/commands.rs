use crate::{
    commands::ascii::{AsciiArgs, command_ascii},
    commands::auto::{AutoArgs, command_auto},
    commands::check::{CheckArgs, command_check},
    commands::comments::{CommentsArgs, command_comments},
    commands::commit::{CommitArgs, command_commit},
    commands::fix_perms::{FixPermsArgs, command_fix_perms},
    commands::ignore::{IgnoreArgs, UnignoreArgs, command_ignore, command_unignore},
    commands::init_repo::command_init_repo,
    commands::install::{InstallArgs, command_install},
    commands::run::{RunArgs, command_run},
    commands::uninstall::{UninstallArgs, command_uninstall},
    common::AppPaths,
    error::AppError,
};
use clap::{Parser, Subcommand};
use clap_verbosity_flag::Verbosity;

mod ascii;
mod auto;
mod check;
mod comments;
mod commit;
mod fix_perms;
mod ignore;
mod init_repo;
mod install;
mod run;
mod uninstall;

#[derive(Parser, Debug)]
#[command(
    about,
    author,
    name = "goh",
    version,
    help_template = "\
{before-help}{name} {version}
{author-with-newline}{about}

{usage-heading} {usage}

{all-args}{after-help}
"
)]
pub(crate) struct Cli {
    #[clap(subcommand)]
    command: Commands,
    #[command(flatten)]
    pub(crate) verbosity: Verbosity,
}

#[derive(Subcommand, Debug)]
enum Commands {
    #[command(about = "Install hooks")]
    Install(InstallArgs),
    #[command(about = "Uninstall hooks")]
    Uninstall(UninstallArgs),
    #[command(
        about = "Create local hook folders in this repository",
        long_about = "Create the versioned and unversioned hook folders for this repository.",
        after_long_help = r#"WHAT IT CREATES
  <root>/.git-overhooks/<hook>.d        commit scripts here to share them
  <git-dir>/.git-overhooks/<hook>.d     keep scripts for this checkout only
  One folder for every Git hook. Existing folders are kept. The git directory
  is per worktree, so each checkout gets its own unversioned folder.

  The command does not change core.hooksPath. Run `goh install` once for the
  global hooks.

EXIT CODE
  0  the folders exist
  1  git failed or the current folder is not a repository"#
    )]
    InitRepo,
    #[command(
        about = "Enforce comment rules (keyword, length, ascii)",
        long_about = comments::LONG_ABOUT,
        after_long_help = comments::help()
    )]
    Comments(CommentsArgs),
    #[command(
        about = "Check test names and assert messages are ascii-only",
        long_about = ascii::LONG_ABOUT,
        after_long_help = ascii::help()
    )]
    Ascii(AsciiArgs),
    #[command(
        about = "Ignore built-in checks and actions for a repository",
        long_about = ignore::IGNORE_LONG_ABOUT,
        after_long_help = ignore::ignore_help()
    )]
    Ignore(IgnoreArgs),
    #[command(
        about = "Enable built-in checks and actions again",
        long_about = ignore::UNIGNORE_LONG_ABOUT,
        after_long_help = ignore::UNIGNORE_HELP
    )]
    Unignore(UnignoreArgs),
    #[command(
        about = "Diagnose core.hooksPath drift",
        long_about = check::LONG_ABOUT,
        after_long_help = check::AFTER_LONG_HELP
    )]
    Check(CheckArgs),
    #[command(
        about = "Set executable bits on hook scripts (Unix)",
        long_about = fix_perms::LONG_ABOUT,
        after_long_help = fix_perms::AFTER_LONG_HELP
    )]
    FixPerms(FixPermsArgs),
    #[command(
        about = "Run a hook manually, without a git commit",
        long_about = run::LONG_ABOUT,
        after_long_help = run::help()
    )]
    Run(RunArgs),
    #[command(
        about = "Stage deletions, mechanical edits and package files",
        long_about = auto::LONG_ABOUT,
        after_long_help = auto::AFTER_LONG_HELP
    )]
    Auto(AutoArgs),
    #[command(
        about = "Create a conventional commit",
        long_about = commit::LONG_ABOUT,
        after_long_help = commit::AFTER_LONG_HELP
    )]
    Commit(CommitArgs),
}

pub(crate) fn run(cli: Cli, app: &AppPaths) -> Result<(), AppError> {
    match cli.command {
        Commands::Install(args) => command_install(&args, app),
        Commands::Uninstall(args) => command_uninstall(&args, app),
        Commands::InitRepo => command_init_repo(),
        Commands::Comments(args) => command_comments(&args, app),
        Commands::Ascii(args) => command_ascii(&args, app),
        Commands::Ignore(args) => command_ignore(&args, app),
        Commands::Unignore(args) => command_unignore(&args, app),
        Commands::Check(args) => command_check(&args, app),
        #[cfg(unix)]
        Commands::FixPerms(args) => command_fix_perms(&args, app),
        #[cfg(not(unix))]
        Commands::FixPerms(args) => {
            command_fix_perms(&args);
            Ok(())
        }
        Commands::Run(args) => command_run(&args, app),
        Commands::Auto(args) => command_auto(&args),
        Commands::Commit(args) => command_commit(&args),
    }
}

#[cfg(test)]
mod tests;
