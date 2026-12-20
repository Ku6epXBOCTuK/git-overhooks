use clap::{Args, Parser};
use goh_core::{
    AppPaths, Error,
    file_set::{self, Mode},
    git_util::repo_root,
};
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(
    name = "goh-ascii",
    version,
    about = "Check test names and assert messages are ascii-only",
    long_about = goh_ascii::LONG_ABOUT,
    after_long_help = goh_ascii::help()
)]
struct Cli {
    #[command(flatten)]
    files: FileSetArgs,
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
    fn mode(&self) -> Mode {
        if self.all {
            Mode::All
        } else if self.staged {
            Mode::Staged
        } else {
            Mode::Changed
        }
    }
}

fn run(cli: &Cli, app: &AppPaths) -> Result<bool, Error> {
    let root = repo_root()?;
    let selection = file_set::collect(&root, cli.files.mode(), app)?;
    let report = goh_ascii::scan(&root, &selection)?;
    goh_ascii::print_report(&report);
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
    fn help_lists_every_checked_extension() {
        let help = Cli::command().render_long_help().to_string();
        let tokens: Vec<&str> = help.split_whitespace().collect();

        for extension in goh_core::Language::extensions().filter_map(|(language, extension)| {
            (language == goh_core::Language::JsTs || language == goh_core::Language::Rust)
                .then_some(extension)
        }) {
            assert!(
                tokens.contains(&extension),
                "ascii help does not mention .{extension}"
            );
        }
    }

    #[test]
    fn help_names_script_names() {
        assert!(goh_ascii::help().contains(goh_ascii::SCRIPT_NAME));
    }

    #[test]
    fn help_mentions_standalone_comments_tool() {
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("goh-comments"), "{help}");
        assert!(!help.contains("goh comments"), "{help}");
    }
}
