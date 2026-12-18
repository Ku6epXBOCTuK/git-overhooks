use std::path::Path;

use clap::Args;
use toml_edit::{DocumentMut, Item};

use crate::{
    common::{AppPaths, CONFIG_FILE},
    error::AppError,
    git_util::repo_root,
    hooks,
};

use self::config::{
    ConfigScope, TargetKind, config_path, ignore_in, names, parse_checks, read_doc, target,
    unignore_in, values,
};

mod config;
#[cfg(test)]
mod tests;

#[derive(Args, Debug)]
pub(super) struct IgnoreArgs {
    #[arg(help = format!("Built-ins to ignore: {} (default: every built-in)", hooks::expected()))]
    pub(crate) checks: Vec<String>,

    #[arg(long, conflicts_with_all = ["project", "list", "folder"], help = "Repository key or glob, e.g. github.com/acme/* (default: the current repository)")]
    pub(crate) repo: Option<String>,

    #[arg(long, conflicts_with_all = ["repo", "project", "list"], help = "Ignore this folder and everything below it, repositories with a remote included")]
    pub(crate) folder: bool,

    #[arg(
        long,
        conflicts_with = "list",
        help = "Write to the project goh.toml instead of the global one"
    )]
    pub(crate) project: bool,

    #[arg(
        long,
        conflicts_with = "checks",
        help = "Print the ignore rules instead of changing them"
    )]
    pub(crate) list: bool,
}

#[derive(Args, Debug)]
pub(super) struct UnignoreArgs {
    #[arg(help = format!("Built-ins to enable again: {} (default: every built-in)", hooks::expected()))]
    pub(crate) checks: Vec<String>,

    #[arg(long, conflicts_with_all = ["project", "folder"], help = "Repository key or glob, e.g. github.com/acme/* (default: the current repository)")]
    pub(crate) repo: Option<String>,

    #[arg(long, conflicts_with_all = ["repo", "project"], help = "Bring back this folder and everything below it")]
    pub(crate) folder: bool,

    #[arg(long, help = "Change the project goh.toml instead of the global one")]
    pub(crate) project: bool,
}
pub(super) fn command_ignore(args: &IgnoreArgs, app: &AppPaths) -> Result<(), AppError> {
    if args.list {
        return list(app);
    }

    let scope = if args.project {
        ConfigScope::Project
    } else {
        ConfigScope::Global
    };
    let path = config_path(scope, app)?;
    let target_kind = if args.folder {
        TargetKind::Folder
    } else {
        TargetKind::Repository
    };
    let key = target(args.repo.as_deref(), target_kind)?;
    let checks = parse_checks(&args.checks)?;

    ignore_in(&path, &key, &checks)?;

    if checks.is_empty() {
        println!("[goh] ignored every built-in for {key}");
    } else {
        println!("[goh] ignored {} for {key}", names(&checks));
    }
    println!("[goh] config: {}", path.display());

    Ok(())
}

pub(super) fn command_unignore(args: &UnignoreArgs, app: &AppPaths) -> Result<(), AppError> {
    let scope = if args.project {
        ConfigScope::Project
    } else {
        ConfigScope::Global
    };
    let path = config_path(scope, app)?;
    let target_kind = if args.folder {
        TargetKind::Folder
    } else {
        TargetKind::Repository
    };
    let key = target(args.repo.as_deref(), target_kind)?;
    let checks = parse_checks(&args.checks)?;

    let left = unignore_in(&path, &key, &checks)?;

    if checks.is_empty() {
        println!("[goh] {key} has every built-in enabled again");
    } else if left.is_empty() {
        println!("[goh] {} is enabled again for {key}", names(&checks));
    } else {
        println!(
            "[goh] {} is enabled again for {key}, still ignored: {}",
            names(&checks),
            names(&left)
        );
    }
    println!("[goh] config: {}", path.display());

    Ok(())
}

fn block(path: &Path, doc: &DocumentMut) {
    println!("[goh] {}", path.display());

    let Some(hooks) = doc.get("hooks").and_then(Item::as_table) else {
        println!("  no rules");
        return;
    };

    let disabled = hooks.get("disabled").map_or_default(values);
    if !disabled.is_empty() {
        println!("  every repository: {}", disabled.join(", "));
    }

    let repos = hooks
        .get("repos")
        .and_then(Item::as_table)
        .map_or_default(|table| {
            table
                .iter()
                .map(|(key, item)| (key.to_string(), values(item)))
                .collect::<Vec<_>>()
        });

    for (key, checks) in &repos {
        println!("  {key}: {}", checks.join(", "));
    }

    if disabled.is_empty() && repos.is_empty() {
        println!("  no rules");
    }
}

fn list(app: &AppPaths) -> Result<(), AppError> {
    let global = app.dir().join(CONFIG_FILE);
    block(&global, &read_doc(&global)?);

    if let Ok(root) = repo_root() {
        let project = root.join(CONFIG_FILE);
        if project.is_file() {
            block(&project, &read_doc(&project)?);
        }
        println!("[goh] current repo: {}", hooks::repo_key(&root));
    } else {
        let cwd = std::env::current_dir()?;
        println!("[goh] current folder: {}", hooks::path_key(&cwd));
    }

    Ok(())
}

pub(super) const IGNORE_LONG_ABOUT: &str =
    "Ignore built-in checks and actions for a repository, wholly or one by one.";

pub(super) fn ignore_help() -> String {
    format!(
        r#"WHERE THE RULES LIVE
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
  goh ignore --list                       show the rules"#,
        hooks::help_rows()
    )
}

pub(super) const UNIGNORE_LONG_ABOUT: &str =
    "Enable built-in checks and actions again for a repository, wholly or one by one.";

pub(super) const UNIGNORE_HELP: &str = r#"The inverse of goh ignore, with the same keys and built-ins.
  goh unignore                    every built-in is back for the current repository
  goh unignore format             only the formatter is back
  goh unignore tasks              only task closing after commits is back
  goh unignore --folder format    every project under this folder again
  goh unignore --repo "github.com/acme/*"
  goh unignore --project          change the project goh.toml"#;
