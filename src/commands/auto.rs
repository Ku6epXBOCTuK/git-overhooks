use std::collections::BTreeMap;

use clap::Args;
use tracing::info;

use crate::{
    error::AppError,
    git_util::{RepoPaths, git_bytes, read_staged_bytes},
    staging::{self, SourcePair},
};

#[derive(Args, Debug)]
pub struct AutoArgs {
    #[arg(long, help = "Show the hunk decision without changing the index")]
    pub dry_run: bool,
}

pub fn command_auto(args: &AutoArgs) -> Result<(), AppError> {
    let paths = RepoPaths::discover()?;
    // NOTE: -U0 keeps one changed line per group, so the detectors see each edit.
    let diff = git_bytes(
        &paths.root,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--unified=0",
            "--no-color",
        ],
    )?;
    let groups = staging::groups(&diff)?;

    let mut sources: BTreeMap<String, SourcePair> = BTreeMap::new();
    for group in &groups {
        if !sources.contains_key(&group.file) {
            let worktree = std::fs::read_to_string(paths.root.join(&group.file))?;
            let indexed = read_staged_bytes(&paths.root, &group.file)?
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default();
            sources.insert(
                group.file.clone(),
                SourcePair::parse(&indexed, &worktree, &group.file),
            );
        }
    }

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

    if args.dry_run {
        println!(
            "[goh] auto: {} hunk(s) would be staged, {} skipped",
            accepted.len(),
            skipped
        );
        return Ok(());
    }

    staging::apply(&paths.root, &accepted)?;
    println!(
        "[goh] auto: {} hunk(s) staged, {} skipped",
        accepted.len(),
        skipped
    );

    Ok(())
}
