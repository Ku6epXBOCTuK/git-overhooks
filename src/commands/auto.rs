use clap::Args;
use tracing::info;

use crate::{
    error::AppError,
    git_util::RepoPaths,
    staging::{self, HunkAction},
};

#[derive(Args, Debug)]
pub struct AutoArgs {
    #[arg(long, help = "Show the hunk decision without changing the index")]
    pub dry_run: bool,
}

pub fn command_auto(args: &AutoArgs) -> Result<(), AppError> {
    let paths = RepoPaths::discover()?;
    let plan = staging::plan(&paths.root)?;

    for outcome in plan.outcomes() {
        match outcome.action {
            HunkAction::Staged { removes, adds } => {
                if removes {
                    info!(
                        "Stage removals in {} at line {}",
                        outcome.file, outcome.old_start
                    );
                }
                if adds {
                    info!(
                        "Stage additions in {} at line {}",
                        outcome.file, outcome.new_start
                    );
                }
            }
            HunkAction::Skipped => {
                info!(
                    "Skip mixed hunk in {} at line {}",
                    outcome.file, outcome.new_start
                );
            }
        }
    }

    let summary = plan.summary();
    if args.dry_run {
        println!(
            "[goh] auto: {} deleted, {} whole file(s), {} hunk(s) would be staged, {} skipped",
            summary.deleted, summary.whole_files, summary.accepted, summary.skipped
        );
        return Ok(());
    }

    plan.apply()?;
    println!(
        "[goh] auto: {} deleted, {} whole file(s), {} hunk(s) staged, {} skipped",
        summary.deleted, summary.whole_files, summary.accepted, summary.skipped
    );

    Ok(())
}
