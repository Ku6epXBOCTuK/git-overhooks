use clap::{Args, Parser};
use goh_core::{
    AppPaths, Error,
    file_set::{self, Mode, WorktreeMode},
    git_util::repo_root,
};
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(
    name = "goh-comments",
    version,
    about = "Enforce comment rules (keyword, length, ascii)",
    long_about = goh_comments::LONG_ABOUT,
    after_long_help = goh_comments::help()
)]
struct Cli {
    #[command(flatten)]
    files: FileSetArgs,

    #[arg(
        long,
        conflicts_with = "staged",
        help = "Rewrite files instead of only reporting: normalize keywords and cut long blocks"
    )]
    write: bool,

    #[arg(
        long,
        help = "Allow removing comments that have no keyword (applied together with --write)"
    )]
    remove: bool,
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

    fn worktree_mode(&self) -> WorktreeMode {
        if self.all {
            WorktreeMode::All
        } else {
            WorktreeMode::Changed
        }
    }
}

fn run(cli: &Cli, app: &AppPaths) -> Result<bool, Error> {
    let root = repo_root()?;
    let remove = if cli.remove {
        goh_comments::Remove::Remove
    } else {
        goh_comments::Remove::Keep
    };
    let report = if cli.write {
        let files = file_set::collect_worktree(&root, cli.files.worktree_mode(), app)?;
        goh_comments::rewrite(&root, &files, remove, app)?
    } else {
        let selection = file_set::collect(&root, cli.files.mode(), app)?;
        goh_comments::check(&root, &selection, remove, app)?
    };
    goh_comments::print_report(&report);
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

    fn help() -> String {
        Cli::command().render_long_help().to_string()
    }

    #[test]
    fn rejects_staged_write() {
        let error = Cli::try_parse_from(["goh-comments", "--staged", "--write"]).unwrap_err();
        let text = error.to_string();
        assert!(
            text.contains("--staged") || text.contains("--write"),
            "{text}"
        );
    }

    #[test]
    fn help_lists_every_checked_extension() {
        let help = help();
        let tokens: Vec<&str> = help.split_whitespace().collect();

        for (_, extension) in goh_core::Language::extensions() {
            assert!(
                tokens.contains(&extension),
                "comments help does not mention .{extension}"
            );
        }
    }

    #[test]
    fn help_mentions_every_config_key() {
        let value: toml::Value = toml::from_str(goh_comments::DEFAULT_CONFIG).unwrap();
        let keys = value["comments"].as_table().unwrap();
        let help = help();

        for key in keys.keys() {
            assert!(help.contains(key), "help does not mention [{key}]");
        }
    }

    #[test]
    fn help_names_script_name() {
        assert!(help().contains(goh_comments::SCRIPT_NAME));
    }

    #[test]
    fn help_explains_plain_doc_paths() {
        let help = help();
        let section = help
            .split("COMMENTS")
            .nth(1)
            .unwrap()
            .split("RULES")
            .next()
            .unwrap();
        assert!(section.contains("doc_paths"), "{section}");
        assert!(section.contains("declaration"), "{section}");
    }

    #[test]
    fn help_explains_directives() {
        let help = help();
        let section = help
            .split("COMMENTS")
            .nth(1)
            .unwrap()
            .split("RULES")
            .next()
            .unwrap();
        assert!(section.contains("@vitest-environment"), "{section}");
        assert!(section.contains("ignores case"), "{section}");
        assert!(help.contains("default []"), "{help}");
    }
}
