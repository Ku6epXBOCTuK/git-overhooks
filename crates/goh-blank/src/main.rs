use clap::{Args, Parser};
use goh_core::{
    AppPaths, Error,
    file_set::{self, Mode as FileMode, WorktreeMode},
    git_util::repo_root,
};
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(
    name = "goh-blank",
    version,
    about = "Normalize blank lines between code blocks",
    long_about = goh_blank::LONG_ABOUT,
    after_long_help = goh_blank::help()
)]
struct Cli {
    #[command(flatten)]
    files: FileSetArgs,

    #[arg(
        long,
        conflicts_with = "write",
        help = "Report spacing differences (default)"
    )]
    check: bool,

    #[arg(
        long,
        conflicts_with = "staged",
        help = "Rewrite files in the working tree instead of only reporting"
    )]
    write: bool,
}

#[derive(Args, Debug)]
struct FileSetArgs {
    #[arg(long, help = "Check every file in the repository except ignored ones")]
    all: bool,

    #[arg(
        long,
        conflicts_with = "all",
        help = "Check only staged files (the set the pre-commit hook sees)"
    )]
    staged: bool,
}

impl FileSetArgs {
    fn mode(&self) -> FileMode {
        if self.all {
            FileMode::All
        } else if self.staged {
            FileMode::Staged
        } else {
            FileMode::Changed
        }
    }

    fn worktree_mode(&self) -> WorktreeMode {
        if self.all {
            WorktreeMode::All
        } else {
            WorktreeMode::Changed
        }
    }
}

impl Cli {
    fn mode(&self) -> goh_blank::Mode {
        if self.write {
            goh_blank::Mode::Write
        } else {
            goh_blank::Mode::Check
        }
    }
}

fn run(cli: &Cli, app: &AppPaths) -> Result<bool, Error> {
    let root = repo_root()?;
    let report = if cli.mode() == goh_blank::Mode::Write {
        let files = file_set::collect_worktree(&root, cli.files.worktree_mode(), app)?;
        goh_blank::rewrite(&root, &files)?
    } else {
        let selection = file_set::collect(&root, cli.files.mode(), app)?;
        goh_blank::check(&root, &selection)?
    };
    goh_blank::print_report(&report);
    Ok(!report.failed())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let app = match AppPaths::discover() {
        Ok(app) => app,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::from(1);
        }
    };

    match run(&cli, &app) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(err) => {
            eprintln!("Error: {err}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn rejects_staged_write() {
        let error = Cli::try_parse_from(["goh-blank", "--staged", "--write"]).unwrap_err();
        let text = error.to_string();
        assert!(
            text.contains("--staged") || text.contains("--write"),
            "{text}"
        );
    }

    #[test]
    fn rejects_check_write() {
        let error = Cli::try_parse_from(["goh-blank", "--check", "--write"]).unwrap_err();
        let text = error.to_string();
        assert!(
            text.contains("--check") || text.contains("--write"),
            "{text}"
        );
    }

    #[test]
    fn mode_defaults_to_check() {
        let cli = Cli::try_parse_from(["goh-blank"]).unwrap();
        assert_eq!(cli.mode(), goh_blank::Mode::Check);
        let cli = Cli::try_parse_from(["goh-blank", "--write"]).unwrap();
        assert_eq!(cli.mode(), goh_blank::Mode::Write);
    }

    #[test]
    fn help_lists_every_checked_extension() {
        let help = Cli::command().render_long_help().to_string();
        let tokens: Vec<&str> = help.split_whitespace().collect();

        for (language, extension) in goh_core::Language::extensions() {
            if language == goh_core::Language::JsTs || language == goh_core::Language::Rust {
                assert!(
                    tokens.contains(&extension),
                    "blank help does not mention .{extension}"
                );
            }
        }
    }
}
