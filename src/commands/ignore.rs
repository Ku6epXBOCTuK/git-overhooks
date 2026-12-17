use std::path::{Path, PathBuf};

use clap::Args;
use toml_edit::{Array, DocumentMut, Item, Table, Value};

use crate::{
    common::{AppPaths, CONFIG_FILE},
    error::AppError,
    git_util::repo_root,
    hooks::{self, Builtin, WILDCARD},
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfigScope {
    Global,
    Project,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetKind {
    Repository,
    Folder,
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

fn config_path(scope: ConfigScope, app: &AppPaths) -> Result<PathBuf, AppError> {
    match scope {
        ConfigScope::Project => Ok(repo_root()?.join(CONFIG_FILE)),
        ConfigScope::Global => Ok(app.dir().join(CONFIG_FILE)),
    }
}

fn target(repo: Option<&str>, kind: TargetKind) -> Result<String, AppError> {
    if kind == TargetKind::Folder {
        return hooks::folder_key(&std::env::current_dir()?);
    }

    if let Some(repo) = repo {
        let repo = repo.trim();
        if repo.is_empty() {
            return Err(AppError::Unknown("empty --repo value".to_string()));
        }
        return Ok(hooks::normalize_key(repo));
    }

    let root = repo_root().map_err(|_| {
        AppError::InvalidArgument(
            "not a git repository: use --folder to ignore this folder and everything below"
                .to_string(),
        )
    })?;

    Ok(hooks::repo_key(&root))
}

fn parse_checks(names: &[String]) -> Result<Vec<Builtin>, AppError> {
    let mut checks = Vec::new();

    for name in names {
        let check = Builtin::parse(name).ok_or_else(|| {
            AppError::Unknown(format!(
                "unknown built-in {name:?}: expected {}",
                hooks::expected()
            ))
        })?;
        if !checks.contains(&check) {
            checks.push(check);
        }
    }

    Ok(checks)
}

fn names(checks: &[Builtin]) -> String {
    checks
        .iter()
        .map(|check| check.name())
        .collect::<Vec<_>>()
        .join(", ")
}

fn values(item: &Item) -> Vec<String> {
    item.as_array().map_or_default(|array| {
        array
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    })
}

fn read_doc(path: &Path) -> Result<DocumentMut, AppError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(DocumentMut::new()),
        Err(err) => return Err(err.into()),
    };

    text.parse::<DocumentMut>().map_err(|err| AppError::Config {
        path: path.display().to_string(),
        message: err.to_string(),
    })
}

fn save_doc(path: &Path, doc: &DocumentMut) -> Result<(), AppError> {
    std::fs::write(path, doc.to_string())?;
    Ok(())
}

fn repos_table<'a>(doc: &'a mut DocumentMut, path: &Path) -> Result<&'a mut Table, AppError> {
    let hooks = doc
        .entry("hooks")
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| AppError::Config {
            path: path.display().to_string(),
            message: "hooks must be a table".to_string(),
        })?;

    if hooks.get("repos").is_none() {
        hooks.insert("repos", Item::Table(Table::new()));
    }

    hooks
        .get_mut("repos")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| AppError::Config {
            path: path.display().to_string(),
            message: "hooks.repos must be a table".to_string(),
        })
}

fn existing_repos(doc: &mut DocumentMut) -> Option<&mut Table> {
    doc.get_mut("hooks")?
        .as_table_mut()?
        .get_mut("repos")?
        .as_table_mut()
}

fn write_entry(
    doc: &mut DocumentMut,
    path: &Path,
    key: &str,
    checks: &[String],
) -> Result<(), AppError> {
    let mut array = Array::new();
    for check in checks {
        array.push(check.as_str());
    }
    repos_table(doc, path)?.insert(key, Item::Value(Value::Array(array)));
    Ok(())
}

fn cleanup(doc: &mut DocumentMut) {
    let Some(hooks) = doc.get_mut("hooks").and_then(Item::as_table_mut) else {
        return;
    };

    let empty = hooks
        .get("repos")
        .and_then(Item::as_table)
        .is_some_and(Table::is_empty);

    if empty {
        hooks.remove("repos");
    }

    if hooks.is_empty() {
        doc.as_table_mut().remove("hooks");
    }
}

pub(crate) fn ignore_in(path: &Path, key: &str, checks: &[Builtin]) -> Result<(), AppError> {
    let mut doc = read_doc(path)?;

    let mut added: Vec<String> = checks
        .iter()
        .map(|check| check.name().to_string())
        .collect();
    if added.is_empty() {
        added.push(WILDCARD.to_string());
    }

    let mut merged = existing_repos(&mut doc)
        .and_then(|repos| repos.get(key))
        .map_or_default(values);

    for check in added {
        if !merged.contains(&check) {
            merged.push(check);
        }
    }

    write_entry(&mut doc, path, key, &merged)?;
    save_doc(path, &doc)
}

pub(crate) fn unignore_in(
    path: &Path,
    key: &str,
    checks: &[Builtin],
) -> Result<Vec<Builtin>, AppError> {
    let mut doc = read_doc(path)?;

    let existing = existing_repos(&mut doc)
        .and_then(|repos| repos.get(key))
        .map(values);

    let Some(existing) = existing else {
        return Err(AppError::Unknown(format!("{key} is not ignored")));
    };

    if !checks.is_empty() && existing.iter().any(|check| check == WILDCARD) {
        return Err(AppError::InvalidArgument(format!(
            "{key} ignores every built-in: run `goh unignore` without names to enable them again"
        )));
    }

    let removed: Vec<String> = checks
        .iter()
        .map(|check| check.name().to_string())
        .collect();
    let left: Vec<String> = if removed.is_empty() {
        Vec::new()
    } else {
        existing
            .into_iter()
            .filter(|check| !removed.contains(check))
            .collect()
    };

    if left.is_empty() {
        if let Some(repos) = existing_repos(&mut doc) {
            repos.remove(key);
        }
        cleanup(&mut doc);
        save_doc(path, &doc)?;
        return Ok(Vec::new());
    }

    write_entry(&mut doc, path, key, &left)?;
    save_doc(path, &doc)?;

    Ok(left
        .iter()
        .filter_map(|check| Builtin::parse(check))
        .collect())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::Check;
    use std::fs;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join(CONFIG_FILE)
    }

    #[test]
    fn ignore_adds_an_entry_and_keeps_comments() {
        let path = temp("goh-ignore-write-1");
        fs::write(&path, "[comments]\nmax_lines = 3\n").unwrap();

        ignore_in(&path, "github.com/acme/tool", &[Check::Format.into()]).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("[comments]"), "{text}");
        assert!(text.contains("github.com/acme/tool"), "{text}");
        assert!(text.contains("format"), "{text}");

        let doc = read_doc(&path).unwrap();
        let repos = doc["hooks"]["repos"].as_table().unwrap();
        assert_eq!(values(&repos["github.com/acme/tool"]), vec!["format"]);
    }

    #[test]
    fn ignore_without_checks_writes_the_wildcard() {
        let path = temp("goh-ignore-write-2");
        ignore_in(&path, "github.com/acme/tool", &[]).unwrap();

        let doc = read_doc(&path).unwrap();
        let repos = doc["hooks"]["repos"].as_table().unwrap();
        assert_eq!(values(&repos["github.com/acme/tool"]), vec!["*"]);
    }

    #[test]
    fn ignore_merges_with_an_existing_entry() {
        let path = temp("goh-ignore-write-3");
        ignore_in(&path, "github.com/acme/tool", &[Check::Format.into()]).unwrap();
        ignore_in(&path, "github.com/acme/tool", &[Check::Comments.into()]).unwrap();

        let doc = read_doc(&path).unwrap();
        let repos = doc["hooks"]["repos"].as_table().unwrap();
        assert_eq!(
            values(&repos["github.com/acme/tool"]),
            vec!["format", "comments"]
        );
    }

    #[test]
    fn unignore_removes_one_check_and_keeps_the_rest() {
        let path = temp("goh-ignore-write-4");
        ignore_in(
            &path,
            "github.com/acme/tool",
            &[Check::Format.into(), Check::Comments.into()],
        )
        .unwrap();

        let left = unignore_in(&path, "github.com/acme/tool", &[Check::Format.into()]).unwrap();
        assert_eq!(left, vec![Builtin::from(Check::Comments)]);

        let doc = read_doc(&path).unwrap();
        let repos = doc["hooks"]["repos"].as_table().unwrap();
        assert_eq!(values(&repos["github.com/acme/tool"]), vec!["comments"]);
    }

    #[test]
    fn unignore_without_checks_removes_the_entry_and_the_table() {
        let path = temp("goh-ignore-write-5");
        fs::write(&path, "[comments]\nmax_lines = 3\n").unwrap();
        ignore_in(&path, "github.com/acme/tool", &[]).unwrap();

        unignore_in(&path, "github.com/acme/tool", &[]).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("hooks"), "{text}");
        assert!(text.contains("[comments]"), "{text}");
    }

    #[test]
    fn unignore_specific_check_of_wildcard_is_an_error() {
        let path = temp("goh-ignore-write-9");
        ignore_in(&path, "github.com/acme/tool", &[]).unwrap();

        let err = unignore_in(&path, "github.com/acme/tool", &[Check::Format.into()]).unwrap_err();
        assert!(err.to_string().contains("without names"), "{err}");

        let doc = read_doc(&path).unwrap();
        let repos = doc["hooks"]["repos"].as_table().unwrap();
        assert_eq!(values(&repos["github.com/acme/tool"]), vec!["*"]);
    }

    #[test]
    fn unignore_of_an_unknown_repo_is_an_error() {
        let path = temp("goh-ignore-write-6");
        let err = unignore_in(&path, "github.com/acme/tool", &[]).unwrap_err();
        assert!(err.to_string().contains("not ignored"), "{err}");
    }

    #[test]
    fn broken_file_is_an_error() {
        let path = temp("goh-ignore-write-7");
        fs::write(&path, "[hooks\n").unwrap();
        assert!(ignore_in(&path, "github.com/acme/tool", &[]).is_err());
    }

    #[test]
    fn folder_rule_is_written_and_removed() {
        let path = temp("goh-ignore-write-8");
        let folder = std::env::temp_dir().join(format!("goh-ignore-folder-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let key = hooks::folder_key(&folder).unwrap();

        ignore_in(&path, &key, &[Check::Format.into()]).unwrap();
        let doc = read_doc(&path).unwrap();
        let repos = doc["hooks"]["repos"].as_table().unwrap();
        assert_eq!(values(repos.get(&key).unwrap()), vec!["format"]);

        unignore_in(&path, &key, &[Check::Format.into()]).unwrap();
        assert!(read_doc(&path).unwrap().get("hooks").is_none());

        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn folder_target_is_the_current_folder_prefix() {
        let key = target(None, TargetKind::Folder).unwrap();
        assert!(key.ends_with("/*"), "{key}");
        assert!(!key.contains('\\'), "{key}");
    }

    #[test]
    fn ignore_accepts_the_tasks_action() {
        assert_eq!(
            parse_checks(&["tasks".to_string()]).unwrap(),
            vec![Builtin::Action(crate::hooks::Action::Tasks)]
        );
    }
}
