use super::*;
use crate::hooks::sources;
use crate::hooks::{Builtin, Check};
use clap::CommandFactory;

fn comments_help() -> String {
    let mut command = Cli::command();
    command
        .find_subcommand_mut("comments")
        .unwrap()
        .render_long_help()
        .to_string()
}

fn ascii_help() -> String {
    let mut command = Cli::command();
    command
        .find_subcommand_mut("ascii")
        .unwrap()
        .render_long_help()
        .to_string()
}

#[test]
fn comments_rejects_staged_write() {
    let cli = Cli::try_parse_from(["goh", "comments", "--staged", "--write"]).unwrap();
    let err = run(cli, &crate::common::test_app("commands")).unwrap_err();
    assert!(err.to_string().contains("--staged"), "{err}");
}

#[test]
fn help_lists_every_checked_extension() {
    let comments = comments_help();
    let comment_tokens: Vec<&str> = comments.split_whitespace().collect();
    for (_, extension) in crate::syntax::Language::extensions() {
        assert!(
            comment_tokens.contains(&extension),
            "comments help does not mention .{extension}"
        );
    }

    let ascii = ascii_help();
    let ascii_tokens: Vec<&str> = ascii.split_whitespace().collect();
    for extension in crate::ascii::js_ts_extensions()
        .into_iter()
        .chain(crate::ascii::rust_extensions())
    {
        assert!(
            ascii_tokens.contains(&extension),
            "ascii help does not mention .{extension}"
        );
    }
}

#[test]
fn help_mentions_every_config_key() {
    let value: toml::Value = toml::from_str(crate::comments::config::DEFAULT_CONFIG).unwrap();
    let keys = value["comments"].as_table().unwrap();
    let help = comments_help();

    for key in keys.keys() {
        assert!(help.contains(key), "help does not mention [{key}]");
    }
}

#[test]
fn help_explains_plain_doc_paths() {
    let help = comments_help();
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
    let help = comments_help();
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

#[test]
fn check_help_explains_the_force_hint() {
    let mut command = Cli::command();
    let help = command
        .find_subcommand_mut("check")
        .unwrap()
        .render_long_help()
        .to_string();

    assert!(help.contains("install --force"), "{help}");
    assert!(help.contains("EXIT CODES"), "{help}");
}

#[test]
fn help_names_come_from_the_builtin_table() {
    let mut command = Cli::command();

    let ignore = command
        .find_subcommand_mut("ignore")
        .unwrap()
        .render_long_help()
        .to_string();
    for builtin in Builtin::ALL {
        assert!(ignore.contains(builtin.name()), "{ignore}");
    }

    let ascii = command
        .find_subcommand_mut("ascii")
        .unwrap()
        .render_long_help()
        .to_string();
    assert!(ascii.contains(Check::Ascii.script_name()), "{ascii}");

    let comments = comments_help();
    assert!(
        comments.contains(Check::Comments.script_name()),
        "{comments}"
    );
}

#[test]
fn run_help_describes_manual_execution() {
    let mut command = Cli::command();
    let help = command
        .find_subcommand_mut("run")
        .unwrap()
        .render_long_help()
        .to_string();

    assert!(
        help.contains("Run the hook steps that git would run"),
        "{help}"
    );
    assert!(help.contains("ARGUMENTS"), "{help}");
    assert!(help.contains("SOURCES"), "{help}");
    assert!(help.contains("HOOKS"), "{help}");
    for row in sources::help_rows().lines() {
        assert!(help.contains(row.trim()), "{help}");
    }
}

#[test]
fn init_repo_help_explains_both_trees() {
    let mut command = Cli::command();
    let help = command
        .find_subcommand_mut("init-repo")
        .unwrap()
        .render_long_help()
        .to_string();

    assert!(help.contains(".git-overhooks"), "{help}");
    assert!(help.contains("core.hooksPath"), "{help}");
}

#[test]
fn run_keeps_arguments_after_separator() {
    let cli = Cli::try_parse_from(["goh", "run", "pre-commit", "--", "-v", "file.sh"]).unwrap();

    match cli.command {
        Commands::Run(args) => {
            assert_eq!(args.hook, "pre-commit");
            assert_eq!(args.args, ["-v", "file.sh"]);
        }
        _ => panic!("run must capture the arguments"),
    }
}

#[test]
fn run_help_lists_every_hook() {
    let mut command = Cli::command();
    let help = command
        .find_subcommand_mut("run")
        .unwrap()
        .render_long_help()
        .to_string();

    for hook in crate::common::GIT_HOOKS {
        assert!(help.contains(hook), "help does not mention [{hook}]");
    }
}

#[test]
fn fix_perms_help_explains_paths_and_windows() {
    let mut command = Cli::command();
    let help = command
        .find_subcommand_mut("fix-perms")
        .unwrap()
        .render_long_help()
        .to_string();

    assert!(help.contains("hooks.d"), "{help}");
    assert!(help.contains("Windows"), "{help}");
}

#[test]
fn fix_perms_takes_an_optional_path() {
    let cli = Cli::try_parse_from(["goh", "fix-perms"]).unwrap();
    assert!(matches!(cli.command, Commands::FixPerms(args) if args.path.is_none()));

    let cli = Cli::try_parse_from(["goh", "fix-perms", "hooks"]).unwrap();
    match cli.command {
        Commands::FixPerms(args) => {
            assert_eq!(args.path, Some(std::path::PathBuf::from("hooks")));
        }
        _ => panic!("fix-perms must accept a path"),
    }
}

#[test]
fn auto_takes_dry_run() {
    let cli = Cli::try_parse_from(["goh", "auto"]).unwrap();
    match cli.command {
        Commands::Auto(args) => assert!(!args.dry_run),
        _ => panic!("auto must be a command"),
    }

    let cli = Cli::try_parse_from(["goh", "auto", "--dry-run"]).unwrap();
    match cli.command {
        Commands::Auto(args) => assert!(args.dry_run),
        _ => panic!("auto must accept --dry-run"),
    }
}

#[test]
fn auto_help_explains_deletions_replacements_and_imports() {
    let mut command = Cli::command();
    let help = command
        .find_subcommand_mut("auto")
        .unwrap()
        .render_long_help()
        .to_string();

    for text in [
        "removed line",
        "empty",
        "interface",
        "struct",
        "enum",
        "attributes",
        "type alias",
        "destructuring",
        "function signature",
        "new function",
        "field path",
        "call argument",
        "rename",
        "import",
        "unstaged",
    ] {
        assert!(help.contains(text), "{text} missing from help");
    }
}

#[test]
fn commit_takes_type_message_and_scope() {
    let cli = Cli::try_parse_from(["goh", "commit", "docs", "meant"]).unwrap();
    match cli.command {
        Commands::Commit(args) => {
            assert_eq!(args.commit_type.as_str(), "docs");
            assert_eq!(args.message, "meant");
            assert!(args.scope.is_none());
        }
        _ => panic!("commit must accept a type and a message"),
    }

    let cli = Cli::try_parse_from(["goh", "commit", "fix", "bug", "parser"]).unwrap();
    match cli.command {
        Commands::Commit(args) => {
            assert_eq!(args.commit_type.as_str(), "fix");
            assert_eq!(args.message, "bug");
            assert_eq!(args.scope.as_deref(), Some("parser"));
        }
        _ => panic!("commit must accept a scope"),
    }
}

#[test]
fn commit_accepts_amend_and_no_edit() {
    let cli = Cli::try_parse_from(["goh", "commit", "fix", "bug", "--amend", "--no-edit"]).unwrap();
    match cli.command {
        Commands::Commit(args) => {
            assert!(args.amend);
            assert!(args.no_edit);
            assert!(args.scope.is_none());
        }
        _ => panic!("commit must accept amend flags"),
    }
}

#[test]
fn commit_rejects_unknown_type() {
    assert!(Cli::try_parse_from(["goh", "commit", "unknown", "bug"]).is_err());
}

#[test]
fn commit_help_examples_arguments_and_hooks() {
    let mut command = Cli::command();
    let help = command
        .find_subcommand_mut("commit")
        .unwrap()
        .render_long_help()
        .to_string();

    assert!(help.contains("TYPE"), "{help}");
    assert!(help.contains("MESSAGE"), "{help}");
    assert!(help.contains("SCOPE"), "{help}");
    assert!(help.contains("fix(parser): bug"), "{help}");
    assert!(help.contains("git commit"), "{help}");
    assert!(
            help.contains("possible values: build, chore, ci, docs, feat, fix, perf, refactor, revert, style, test"),
            "{help}"
        );
}
