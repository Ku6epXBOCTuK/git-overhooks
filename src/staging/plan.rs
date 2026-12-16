use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::{
    error::AppError,
    git_util::{git_bytes, git_error, git_stdin, git_z, read_staged_bytes},
    syntax::{LineRules, SourceAnalysis},
};

use super::{
    classify::{Decision, decide},
    diff::{Group, groups},
    index::{IndexEntry, index_entry, stage_accepted},
    policy::FilePolicy,
};

const MAX_PATHSPEC_BYTES: usize = 16_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkAction {
    Staged { removes: bool, adds: bool },
    Skipped,
}

#[derive(Debug, Clone)]
pub struct HunkOutcome {
    pub file: String,
    pub old_start: usize,
    pub new_start: usize,
    pub action: HunkAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageSummary {
    pub deleted: usize,
    pub whole_files: usize,
    pub accepted: usize,
    pub skipped: usize,
}

pub struct StagePlan {
    root: PathBuf,
    deleted: usize,
    whole_files: BTreeSet<String>,
    whole_count: usize,
    accepted: Vec<(Group, Decision)>,
    baseline: BTreeMap<String, IndexEntry>,
    outcomes: Vec<HunkOutcome>,
    skipped: usize,
}

impl StagePlan {
    pub fn summary(&self) -> StageSummary {
        StageSummary {
            deleted: self.deleted,
            whole_files: self.whole_count,
            accepted: self.accepted.len(),
            skipped: self.skipped,
        }
    }

    pub fn outcomes(&self) -> &[HunkOutcome] {
        &self.outcomes
    }

    pub fn apply(self) -> Result<(), AppError> {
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

pub fn plan(root: &Path) -> Result<StagePlan, AppError> {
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
            FilePolicy::Syntax(_) | FilePolicy::Heuristics => hunk_paths.push(file),
            FilePolicy::Review => {}
        }
    }
    for file in untracked {
        if FilePolicy::from_path(&file) == FilePolicy::WholeFile && whole_files.insert(file) {
            whole_count += 1;
        }
    }

    let mut sources: BTreeMap<String, SourceAnalysis> = BTreeMap::new();
    for file in &hunk_paths {
        let worktree = std::fs::read_to_string(root.join(file))?;
        let indexed = read_staged_bytes(root, file)?
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        let rules = match FilePolicy::from_path(file) {
            FilePolicy::Syntax(language) => language.line_rules(),
            FilePolicy::Heuristics => LineRules::Markup,
            FilePolicy::WholeFile | FilePolicy::Review => continue,
        };
        sources.insert(
            file.clone(),
            SourceAnalysis::parse(&indexed, &worktree, file, rules),
        );
    }

    let mut accepted = Vec::new();
    let mut outcomes = Vec::new();
    let mut skipped = 0usize;
    if !hunk_paths.is_empty() {
        let diff = hunk_diff(root, &hunk_paths)?;
        for group in groups(&diff)? {
            let Some(source) = sources.get(&group.file) else {
                return Err(git_error(
                    "git diff",
                    format!("no source for {}", group.file),
                ));
            };
            let decision = decide(&group, source);
            let action = if decision.any() {
                let action = HunkAction::Staged {
                    removes: decision.removes(),
                    adds: decision.adds(),
                };
                accepted.push((group.clone(), decision));
                action
            } else {
                skipped += 1;
                HunkAction::Skipped
            };
            outcomes.push(HunkOutcome {
                file: group.file.clone(),
                old_start: group.old_start,
                new_start: group.new_start,
                action,
            });
        }
    }

    let mut baseline = BTreeMap::new();
    for (group, _) in &accepted {
        if !baseline.contains_key(&group.file) {
            baseline.insert(group.file.clone(), index_entry(root, &group.file)?);
        }
    }

    Ok(StagePlan {
        root: root.to_path_buf(),
        deleted: deleted_count,
        whole_files,
        whole_count,
        accepted,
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
