use clap::Args;
use tracing::info;

use crate::{
    error::AppError,
    git_util::RepoPaths,
    staging::{self, ChangeAction},
};

#[derive(Args, Debug)]
pub(super) struct AutoArgs {
    #[arg(long, help = "Show the change decision without changing the index")]
    pub(crate) dry_run: bool,
}

pub(super) fn command_auto(args: &AutoArgs) -> Result<(), AppError> {
    let paths = RepoPaths::discover()?;
    let plan = staging::plan(&paths.root)?;

    for outcome in plan.outcomes() {
        match outcome.action {
            ChangeAction::Staged { kind } => {
                info!(
                    "Stage {} in {} at line {}",
                    kind.label(),
                    outcome.file,
                    outcome.line
                );
            }
            ChangeAction::Skipped => {
                info!("Skip change in {} at line {}", outcome.file, outcome.line);
            }
        }
    }

    let summary = plan.summary();
    if args.dry_run {
        println!(
            "[goh] auto: {} deleted, {} whole file(s), {} change(s) would be staged, {} skipped",
            summary.deleted, summary.whole_files, summary.accepted, summary.skipped
        );
        return Ok(());
    }

    plan.apply()?;
    println!(
        "[goh] auto: {} deleted, {} whole file(s), {} change(s) staged, {} skipped",
        summary.deleted, summary.whole_files, summary.accepted, summary.skipped
    );

    Ok(())
}
