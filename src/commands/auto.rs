use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use clap::Args;
use tracing::info;

use crate::{
    error::AppError,
    git_util::{RepoPaths, git_bytes, git_stdin, git_z, read_staged_bytes},
    staging::{self, FilePolicy, SourcePair},
};

const MAX_PATHSPEC_BYTES: usize = 16_000;

#[derive(Args, Debug)]
pub struct AutoArgs {
    #[arg(long, help = "Show the hunk decision without changing the index")]
    pub dry_run: bool,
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

pub fn command_auto(args: &AutoArgs) -> Result<(), AppError> {
    let paths = RepoPaths::discover()?;

    let deleted = git_z(&paths.root, &["ls-files", "--deleted", "-z"])?;
    let modified = git_z(
        &paths.root,
        &["diff", "--name-only", "--diff-filter=ACMRT", "-z"],
    )?;
    let untracked = git_z(
        &paths.root,
        &["ls-files", "--others", "--exclude-standard", "-z"],
    )?;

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

    let mut sources: BTreeMap<String, SourcePair> = BTreeMap::new();
    for file in &hunk_paths {
        let worktree = std::fs::read_to_string(paths.root.join(file))?;
        let indexed = read_staged_bytes(&paths.root, file)?
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        let source = match FilePolicy::from_path(file) {
            FilePolicy::Syntax(language) => SourcePair::parse(&indexed, &worktree, file, language),
            FilePolicy::Heuristics => SourcePair::parse_heuristics(&indexed, &worktree),
            FilePolicy::WholeFile | FilePolicy::Review => continue,
        };
        sources.insert(file.clone(), source);
    }

    let (accepted, skipped) = if hunk_paths.is_empty() {
        (Vec::new(), 0)
    } else {
        let diff = hunk_diff(&paths.root, &hunk_paths)?;
        let groups = staging::groups(&diff)?;

        let mut accepted = Vec::new();
        let mut skipped = 0usize;
        for group in &groups {
            let decision = staging::decide(group, &sources[&group.file]);
            if decision.removed.iter().any(|take| *take) {
                info!(
                    "Stage removals in {} at line {}",
                    group.file, group.old_start
                );
            }
            if decision.added.iter().any(|take| *take) {
                info!(
                    "Stage additions in {} at line {}",
                    group.file, group.new_start
                );
            }
            if decision.any() {
                accepted.push((group.clone(), decision));
            } else {
                skipped += 1;
                info!(
                    "Skip mixed hunk in {} at line {}",
                    group.file, group.new_start
                );
            }
        }
        (accepted, skipped)
    };

    if args.dry_run {
        println!(
            "[goh] auto: {deleted_count} deleted, {whole_count} whole file(s), {} hunk(s) would be staged, {skipped} skipped",
            accepted.len()
        );
        return Ok(());
    }

    if !whole_files.is_empty() {
        git_stdin(
            &paths.root,
            &[
                "--literal-pathspecs",
                "add",
                "-A",
                "--pathspec-from-file=-",
                "--pathspec-file-nul",
            ],
            &nul_paths(whole_files.iter().map(String::as_str)),
        )?;
    }
    staging::apply(&paths.root, &accepted)?;
    println!(
        "[goh] auto: {deleted_count} deleted, {whole_count} whole file(s), {} hunk(s) staged, {skipped} skipped",
        accepted.len()
    );

    Ok(())
}
