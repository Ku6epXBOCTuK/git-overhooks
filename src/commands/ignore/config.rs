use std::path::{Path, PathBuf};

use toml_edit::{Array, DocumentMut, Item, Table, Value};

use goh_core::{AppPaths, CONFIG_FILE, git_util::repo_root};

use crate::{
    error::AppError,
    hooks::{self, Builtin, WILDCARD},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConfigScope {
    Global,
    Project,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TargetKind {
    Repository,
    Folder,
}

pub(super) fn config_path(scope: ConfigScope, app: &AppPaths) -> Result<PathBuf, AppError> {
    match scope {
        ConfigScope::Project => Ok(repo_root()?.join(CONFIG_FILE)),
        ConfigScope::Global => Ok(app.dir().join(CONFIG_FILE)),
    }
}

pub(super) fn target(repo: Option<&str>, kind: TargetKind) -> Result<String, AppError> {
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

pub(super) fn parse_checks(names: &[String]) -> Result<Vec<Builtin>, AppError> {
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

pub(super) fn names(checks: &[Builtin]) -> String {
    checks
        .iter()
        .map(|check| check.name())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn values(item: &Item) -> Vec<String> {
    item.as_array().map_or_default(|array| {
        array
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    })
}

pub(super) fn read_doc(path: &Path) -> Result<DocumentMut, AppError> {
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
