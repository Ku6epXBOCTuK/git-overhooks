use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::{
    error::AppError,
    git_util::{git, git_bytes, git_error, git_stdin},
};

use super::classify::Decision;
use super::diff::Group;

#[derive(Default)]
pub(super) struct FileEdit {
    pub(super) remove: BTreeSet<usize>,
    pub(super) replace: BTreeMap<usize, String>,
    pub(super) insert: BTreeMap<usize, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IndexEntry {
    pub(super) mode: String,
    pub(super) oid: String,
}

pub(super) fn index_entry(root: &Path, file: &str) -> Result<IndexEntry, AppError> {
    let args = ["ls-files", "--stage", "--", file];
    let staged = git(root, &args)?;
    let Some(line) = staged.first() else {
        return Err(git_error("git ls-files --stage", "no index entry"));
    };
    let mut parts = line.split(' ');
    let mode = parts
        .next()
        .ok_or_else(|| git_error("git ls-files --stage", "malformed index entry"))?;
    let oid = parts
        .next()
        .ok_or_else(|| git_error("git ls-files --stage", "malformed index entry"))?;
    Ok(IndexEntry {
        mode: mode.to_string(),
        oid: oid.to_string(),
    })
}

pub(super) fn build_content(old: &[u8], edit: &FileEdit) -> Vec<u8> {
    let trailing = old.ends_with(b"\n") || old.is_empty();
    let mut lines: Vec<&[u8]> = old.split(|byte| *byte == b'\n').collect();
    if old.is_empty() {
        lines.clear();
    } else if old.ends_with(b"\n") {
        lines.pop();
    }

    let mut result: Vec<&[u8]> = Vec::new();
    if let Some(first) = edit.insert.get(&0) {
        result.extend(first.iter().map(String::as_bytes));
    }
    for (index, line) in lines.iter().enumerate() {
        let at = index + 1;
        if edit.remove.contains(&at) {
            if let Some(replacement) = edit.replace.get(&at) {
                result.push(replacement.as_bytes());
            }
        } else {
            result.push(line);
        }
        if let Some(extra) = edit.insert.get(&at) {
            result.extend(extra.iter().map(String::as_bytes));
        }
    }

    let mut content = Vec::new();
    for (index, line) in result.iter().enumerate() {
        if index > 0 {
            content.push(b'\n');
        }
        content.extend_from_slice(line);
    }
    if trailing && !result.is_empty() {
        content.push(b'\n');
    }
    content
}

pub(super) fn stage_accepted(
    root: &Path,
    accepted: &[(Group, Decision)],
    baseline: &BTreeMap<String, IndexEntry>,
) -> Result<(), AppError> {
    if accepted.is_empty() {
        return Ok(());
    }

    let mut files: BTreeMap<&str, FileEdit> = BTreeMap::new();
    for (group, decision) in accepted {
        let edit = files.entry(&group.file).or_default();
        decision.apply_to(edit);
    }

    for (file, edit) in files {
        let current = index_entry(root, file)?;
        let Some(base) = baseline.get(file) else {
            return Err(git_error(
                "git ls-files --stage",
                format!("missing planned index entry for {file}"),
            ));
        };
        if current != *base {
            return Err(git_error(
                "git ls-files --stage",
                format!("index entry for {file} changed since plan"),
            ));
        }
        let old = git_bytes(root, &["show", &format!(":{file}")])?;
        let content = build_content(&old, &edit);
        let hash = git_stdin(root, &["hash-object", "-w", "--stdin"], &content)?;
        let hash = String::from_utf8_lossy(&hash).trim().to_string();
        git(
            root,
            &[
                "update-index",
                "--cacheinfo",
                &format!("{},{hash},{file}", base.mode),
            ],
        )?;
    }

    Ok(())
}
