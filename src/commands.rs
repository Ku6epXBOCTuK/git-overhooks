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
    hooks,
    hooks::sources,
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
        long_about = "Check test names and assert messages are ascii-only.",
        after_long_help = format!(r#"WHY
  Non-ascii titles and messages can break when tests run on another machine
  with a different encoding. Everything reported must be ascii in the source.

CHECKED FILES
  default:   staged, modified and untracked files
  --staged:  staged files only, the content is read from the git index
  --all:     every file in the repository except ignored ones
  A file is checked when its extension is one of:
    {js_ts}   (test frameworks: it, test, describe, specify)
    {rust}                              (Rust: #[test] functions)
  Other files are not checked. Binary and unreadable files are skipped.
  A checked file that is not valid UTF-8 is a finding: broken encoding,
  re-save it as UTF-8. Real binaries are recognized by NUL or control bytes
  (an MPEG video also carries the .ts name) and are skipped silently.
  Nested repositories and ignored paths are skipped like in 'goh comments'.

TITLES
  JS/TS: the first string argument of it(), test(), describe(), specify(),
  including modifier chains like test.skip(), it.each(table)(title) and
  it.each`table`(title).
  Rust: the function name of a #[test] (other attributes between are fine).

ASSERT MESSAGES
  JS/TS: the last pure string argument of assert() and expect()
  (assert(cond, "msg"), expect(value, "msg")).
  Rust: the message literal of assert!, assert_eq!, assert_ne!, debug_assert*!
  and the first literal of panic!() and .expect().

PASSED
  Escaped unicode (\\uXXXX, \\u{{...}}) is ascii in the source and passes.
  Strings inside comments or nested calls are not messages and are ignored.

WRITE MODE
  There is none: nothing is rewritten, the problems are only reported.

EXIT CODE
  0  everything is ascii
  1  non-ascii found, the hook {hook} fails the commit"#,
        js_ts = crate::ascii::js_ts_extensions().join(" "),
        rust = crate::ascii::rust_extensions().join(" "),
        hook = hooks::Check::Ascii.script_name(),
    )
    )]
    Ascii(AsciiArgs),
    #[command(
        about = "Ignore built-in checks and actions for a repository",
        long_about = "Ignore built-in checks and actions for a repository, wholly or one by one.",
        after_long_help = format!(r#"WHERE THE RULES LIVE
  global:   ~/.config/goh/goh.toml
  project:  goh.toml (with --project)
  Nothing is written into the ignored repository unless --project is used.

KEYS
  host/owner/name from remote.origin.url: git@, ssh:// and https:// forms are
  normalized, .git and the user are dropped. Without a remote the absolute
  repository path is the key.
  A key is a glob: github.com/acme/* covers every repository of that owner.

FOLDERS
  --folder takes the current folder: the rule is its absolute path plus /* and
  covers every repository below, clones with a remote included. It does not
  cover a repository rooted in that folder itself; run goh ignore there.
  Outside a repository --folder is required, otherwise goh only prints a hint.

BUILT-INS
{}
  Include the hook and its reserved script name.
  No names means every built-in for that repository.
  A skipped built-in prints a yellow [goh] <name>: ignored line in the hook.
  Manual runs (goh comments, goh ascii) are never affected: the ignore
  only stops the git hook.

EXAMPLES
  goh ignore                              every built-in in the current repository
  goh ignore format                       only the formatter here
  goh ignore tasks                        only task closing after commits here
  goh ignore --folder format              every project under this folder
  goh ignore --repo "github.com/acme/*"   a whole owner, from anywhere
  goh unignore comments                   one built-in is back
  goh ignore --list                       show the rules"#, hooks::help_rows())
    )]
    Ignore(IgnoreArgs),
    #[command(
        about = "Enable built-in checks and actions again",
        long_about = "Enable built-in checks and actions again for a repository, wholly or one by one.",
        after_long_help = r#"The inverse of goh ignore, with the same keys and built-ins.
  goh unignore                    every built-in is back for the current repository
  goh unignore format             only the formatter is back
  goh unignore tasks              only task closing after commits is back
  goh unignore --folder format    every project under this folder again
  goh unignore --repo "github.com/acme/*"
  goh unignore --project          change the project goh.toml"#
    )]
    Unignore(UnignoreArgs),
    #[command(
        about = "Diagnose core.hooksPath drift",
        long_about = "Compare the global core.hooksPath with the installed hooks directory.",
        after_long_help = r#"EXIT CODES
  0  core.hooksPath points to the installed hooks directory
  1  git failed or the hooks directory is missing
  2  core.hooksPath is unset or points elsewhere; run `goh install` or `goh install --force`"#
    )]
    Check(CheckArgs),
    #[command(
        about = "Set executable bits on hook scripts (Unix)",
        long_about = "Recursively add the executable bit to hook scripts on Unix.",
        after_long_help = r#"PATHS
  no PATH:  ~/.config/goh/bin and ~/.config/goh/hooks.d (the scripts goh runs)
  PATH:     every regular file below PATH, for example .git-overhooks,
            .husky, .git-hooks or .git/hooks

  Symlinks are not followed. Existing read and write bits are kept.

WINDOWS
  Executable permissions are not used: goh prints a hint and changes nothing.

EXIT CODE
  0  permissions are set, or the platform is Windows
  1  a file could not be accessed"#
    )]
    FixPerms(FixPermsArgs),
    #[command(
        about = "Run a hook manually, without a git commit",
        long_about = "Run the hook steps that git would run, without making a commit.",
        after_long_help = format!(r#"WHEN TO USE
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
  other the code of the step that failed"#, sources::help_rows(), crate::common::GIT_HOOKS.join(", "))
    )]
    Run(RunArgs),
    #[command(
        about = "Stage deletions, mechanical edits and package files",
        long_about = "Stage mechanical changes classified by syntax trees and package files whole.",
        after_long_help = r#"WHAT IS STAGED
  Deletions of tracked files are staged.

  Manifests and lock files are staged whole, regardless of content:
  Cargo.toml, Cargo.lock, package.json, package-lock.json, pnpm-lock.yaml,
  yarn.lock, pyproject.toml, poetry.lock, go.mod, go.sum and similar known
  package files. New and renamed package files are staged too.

  Rust, TypeScript, JavaScript and JSX files are parsed into syntax trees.
  A change is staged when it is a complete mechanical change between the
  index and the working tree. A single inserted empty line is staged; empty
  lines around unstaged code stay unstaged. A removed line is staged when it
  belongs to a mechanical element; deleting a statement stays unstaged.

  Mechanical elements:
  - A call argument inside an existing call. Changed arguments are checked
    by type checks and tests.
  - A field path such as entity.field1 -> entity.field2.field1 anywhere in
    the code. Review algorithms and control flow, not the field passed to a
    call; wrong fields are caught by type checks and tests.
  - A struct, enum, interface, type alias, field, enum variant, array
    element or import, including its attributes. New declarations of these
    kinds are staged.
  - Attributes of an existing function or existing declaration. Attributes
    of a new function stay unstaged with the function.
  - A change inside an existing destructuring binding.
  - An identifier rename in changed Rust, TypeScript, JavaScript or JSX code.
    The rename maps old names to new names one-to-one, each new name is absent
    from the old file, and every occurrence in the changed region is updated.
    Locals, parameters, functions, types and fields are covered.
  - A function signature of a function already in the index. A signature
    covers attributes, modifiers, name, generics, parameters, where clause
    and return type; its body is not a declaration. A new function stays
    unstaged for review.
  - Whitespace and line reflow that keeps the same tokens.

  Changes stay unstaged for review when they add statements, blocks,
  conditions, operators or literals, add a new destructuring statement or
  change its initializer, edit unparsed macro bodies or comments, remove
  statements, or rename an identifier to an existing name. Shorthand fields,
  labels, keys and string or comment contents stay unstaged. Macro arguments
  that parse as expressions are analyzed like ordinary code. Files that do
  not parse and Svelte, HTML, CSS use the line heuristics fallback. Other
  files, including README and ordinary text files, stay unstaged for review.

SCOPE
  The diff between the index and the working tree is used. Changes already
  staged are left as they are. Untracked source and text files are not part of
  git diff; untracked package files are staged.

EXIT CODE
  0  the command completed, skipped changes are reported
  1  git failed or the current folder is not a repository"#
    )]
    Auto(AutoArgs),
    #[command(
        about = "Create a conventional commit",
        long_about = "Build a conventional header and call git commit.",
        after_long_help = r#"ARGUMENTS
  TYPE     one of the conventional types listed above
  MESSAGE  commit subject, one line
  SCOPE    optional scope, for example parser

OPTIONS
  --amend     replace the previous commit with this one
  --no-edit   pass --no-edit to git; MESSAGE is still the commit subject

EXAMPLES
  goh commit docs "meant"       docs: meant
  goh commit fix "bug" parser   fix(parser): bug
  goh commit fix "bug" --amend --no-edit

HOOKS
  git commit runs the configured hooks, including the ones goh installs.
  A failing hook aborts the commit and the command returns its exit code.

EXIT CODE
  0  the commit was created
  other  git failed or a hook rejected the commit"#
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
mod tests {
    use super::*;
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
        let cli =
            Cli::try_parse_from(["goh", "commit", "fix", "bug", "--amend", "--no-edit"]).unwrap();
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
}
