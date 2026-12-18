use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::{
    error::AppError,
    git_util::{git_bytes, git_error, git_stdin, git_z, read_staged_bytes},
    syntax::SourceAnalysis,
};

use super::{
    classify::{ChangeKind, TextEdit, classify_group},
    diff::groups,
    index::{IndexEntry, index_entry, stage_accepted},
    policy::FilePolicy,
};

const MAX_PATHSPEC_BYTES: usize = 16_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChangeAction {
    Staged { kind: ChangeKind },
    Skipped,
}

#[derive(Debug, Clone)]
pub(crate) struct ChangeOutcome {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) action: ChangeAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StageSummary {
    pub(crate) deleted: usize,
    pub(crate) whole_files: usize,
    pub(crate) accepted: usize,
    pub(crate) skipped: usize,
}

pub(crate) struct StagePlan {
    root: PathBuf,
    deleted: usize,
    whole_files: BTreeSet<String>,
    whole_count: usize,
    accepted: BTreeMap<String, Vec<TextEdit>>,
    accepted_count: usize,
    baseline: BTreeMap<String, IndexEntry>,
    outcomes: Vec<ChangeOutcome>,
    skipped: usize,
}

impl StagePlan {
    pub(crate) fn summary(&self) -> StageSummary {
        StageSummary {
            deleted: self.deleted,
            whole_files: self.whole_count,
            accepted: self.accepted_count,
            skipped: self.skipped,
        }
    }

    pub(crate) fn outcomes(&self) -> &[ChangeOutcome] {
        &self.outcomes
    }

    pub(crate) fn apply(self) -> Result<(), AppError> {
        if !self.whole_files.is_empty() {
            git_stdin(
                &self.root,
                &[
                    "--literal-pathspecs",
                    "add",
                    "-A",
                    "--pathspec-from-file=-",
                    "--pathspec-file-nul",
                ],
                &nul_paths(self.whole_files.iter().map(String::as_str)),
            )?;
        }
        stage_accepted(&self.root, &self.accepted, &self.baseline)
    }
}

pub(crate) fn plan(root: &Path) -> Result<StagePlan, AppError> {
    let deleted = git_z(root, &["ls-files", "--deleted", "-z"])?;
    let modified = git_z(root, &["diff", "--name-only", "--diff-filter=ACMRT", "-z"])?;
    let untracked = git_z(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;

    let deleted_count = deleted.len();
    let mut whole_files: BTreeSet<String> = deleted.into_iter().collect();
    let mut whole_count = 0usize;
    let mut hunk_paths = Vec::new();

    for file in modified {
        match FilePolicy::from_path(&file) {
            FilePolicy::WholeFile => {
                if whole_files.insert(file) {
                    whole_count += 1;
                }
            }
            FilePolicy::Source(_) => hunk_paths.push(file),
            FilePolicy::Review => {}
        }
    }
    for file in untracked {
        if FilePolicy::from_path(&file) == FilePolicy::WholeFile && whole_files.insert(file) {
            whole_count += 1;
        }
    }

    let mut sources: BTreeMap<String, (String, String, SourceAnalysis)> = BTreeMap::new();
    for file in &hunk_paths {
        let path = root.join(file);
        let worktree =
            std::fs::read_to_string(&path).map_err(|source| AppError::Access { path, source })?;
        let indexed = String::from_utf8_lossy(&read_staged_bytes(root, file)?).into_owned();
        let family = match FilePolicy::from_path(file) {
            FilePolicy::Source(family) => family,
            FilePolicy::WholeFile | FilePolicy::Review => continue,
        };
        let analysis = SourceAnalysis::parse(&indexed, &worktree, file, family);
        sources.insert(file.clone(), (indexed, worktree, analysis));
    }

    let mut accepted: BTreeMap<String, Vec<TextEdit>> = BTreeMap::new();
    let mut accepted_count = 0usize;
    let mut outcomes = Vec::new();
    let mut skipped = 0usize;
    if !hunk_paths.is_empty() {
        let diff = hunk_diff(root, &hunk_paths)?;
        for group in groups(&diff)? {
            let Some((old_source, new_source, analysis)) = sources.get(&group.file) else {
                return Err(git_error(
                    "git diff",
                    format!("no source for {}", group.file),
                ));
            };
            let classification = classify_group(&group, old_source, new_source, analysis);
            if classification.changes.is_empty() {
                skipped += 1;
                outcomes.push(ChangeOutcome {
                    file: group.file.clone(),
                    line: group.new_start.max(1),
                    action: ChangeAction::Skipped,
                });
                continue;
            }
            for change in &classification.changes {
                outcomes.push(ChangeOutcome {
                    file: group.file.clone(),
                    line: change.old_line,
                    action: ChangeAction::Staged { kind: change.kind },
                });
            }
            accepted_count += classification.changes.len();
            accepted
                .entry(group.file.clone())
                .or_default()
                .extend(classification.edits);
        }
    }

    let mut baseline = BTreeMap::new();
    for file in accepted.keys() {
        baseline.insert(file.clone(), index_entry(root, file)?);
    }

    Ok(StagePlan {
        root: root.to_path_buf(),
        deleted: deleted_count,
        whole_files,
        whole_count,
        accepted,
        accepted_count,
        baseline,
        outcomes,
        skipped,
    })
}

fn nul_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for path in paths {
        bytes.extend_from_slice(path.as_bytes());
        bytes.push(0);
    }
    bytes
}

fn hunk_diff(root: &Path, paths: &[String]) -> Result<Vec<u8>, AppError> {
    let mut diff = Vec::new();
    let mut start = 0usize;
    let mut size = 0usize;
    for (index, path) in paths.iter().enumerate() {
        let next = path.len() + 1;
        if index > start && size + next > MAX_PATHSPEC_BYTES {
            diff.extend(git_bytes(root, &diff_args(&paths[start..index]))?);
            start = index;
            size = 0;
        }
        size += next;
    }
    if start < paths.len() {
        diff.extend(git_bytes(root, &diff_args(&paths[start..]))?);
    }
    Ok(diff)
}

fn diff_args(paths: &[String]) -> Vec<&str> {
    let mut args = vec![
        "-c",
        "core.quotePath=false",
        "--literal-pathspecs",
        "diff",
        "--unified=0",
        "--no-color",
        "--",
    ];
    args.extend(paths.iter().map(String::as_str));
    args
}
