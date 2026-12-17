use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use crate::{
    error::AppError,
    git_util::{git, git_error, git_stdin, read_staged_bytes},
};

use super::classify::Change;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TextEdit {
    pub(super) old_span: Range<usize>,
    pub(super) replacement: String,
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

pub(super) fn build_content(old: &[u8], edits: &[TextEdit]) -> Vec<u8> {
    let mut sorted: Vec<&TextEdit> = edits.iter().collect();
    sorted.sort_by_key(|edit| edit.old_span.start);
    let mut content = Vec::with_capacity(old.len());
    let mut cursor = 0usize;
    for edit in sorted {
        if edit.old_span.start < cursor || edit.old_span.end > old.len() {
            continue;
        }
        content.extend_from_slice(&old[cursor..edit.old_span.start]);
        content.extend_from_slice(edit.replacement.as_bytes());
        cursor = edit.old_span.end;
    }
    content.extend_from_slice(&old[cursor..]);
    content
}

pub(super) fn stage_accepted(
    root: &Path,
    accepted: &BTreeMap<String, Vec<Change>>,
    baseline: &BTreeMap<String, IndexEntry>,
) -> Result<(), AppError> {
    if accepted.is_empty() {
        return Ok(());
    }

    for (file, changes) in accepted {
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
        let edits: Vec<TextEdit> = changes
            .iter()
            .map(|change| TextEdit {
                old_span: change.old_span.clone(),
                replacement: change.replacement.clone(),
            })
            .collect();
        let old = read_staged_bytes(root, file)?;
        let content = build_content(&old, &edits);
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
