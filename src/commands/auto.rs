use clap::Args;
use tracing::info;

use crate::{
    error::AppError,
    staging::{self, ChangeAction},
};
use goh_core::git_util::RepoPaths;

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

pub(super) const LONG_ABOUT: &str =
    "Stage mechanical changes classified by syntax trees and package files whole.";

pub(super) const AFTER_LONG_HELP: &str = r"WHAT IS STAGED
  Deletions of tracked files are staged.

  Manifests and lock files are staged whole, regardless of content:
  Cargo.toml, Cargo.lock, package.json, package-lock.json, pnpm-lock.yaml,
  yarn.lock, pyproject.toml, poetry.lock, go.mod, go.sum and similar known
  package files. New and renamed package files are staged too.

  Rust, TypeScript, JavaScript and JSX files are parsed into syntax trees.
  A change is staged when it is a complete mechanical change between the
  index and the working tree. A single inserted empty line is staged; empty
  lines around unstaged code stay unstaged. A removed line is staged when it
  belongs to a mechanical element; deleting a statement stays unstaged.

  Mechanical elements:
  - A call argument inside an existing call. Changed arguments are checked
    by type checks and tests.
  - A field path such as entity.field1 -> entity.field2.field1 anywhere in
    the code. Review algorithms and control flow, not the field passed to a
    call; wrong fields are caught by type checks and tests.
  - A struct, enum, interface, type alias, field, enum variant, array
    element or import, including its attributes. New declarations of these
    kinds are staged.
  - Attributes of an existing function or existing declaration. Attributes
    of a new function stay unstaged with the function.
  - A change inside an existing destructuring binding.
  - An identifier rename in changed Rust, TypeScript, JavaScript or JSX code.
    The rename maps old names to new names one-to-one, each new name is absent
    from the old file, and every occurrence in the changed region is updated.
    Locals, parameters, functions, types and fields are covered.
  - A function signature of a function already in the index. A signature
    covers attributes, modifiers, name, generics, parameters, where clause
    and return type; its body is not a declaration. A new function stays
    unstaged for review.
  - Whitespace and line reflow that keeps the same tokens.

  Changes stay unstaged for review when they add statements, blocks,
  conditions, operators or literals, add a new destructuring statement or
  change its initializer, edit unparsed macro bodies or comments, remove
  statements, or rename an identifier to an existing name. Shorthand fields,
  labels, keys and string or comment contents stay unstaged. Macro arguments
  that parse as expressions are analyzed like ordinary code. Files that do
  not parse and Svelte, HTML, CSS use the line heuristics fallback. Other
  files, including README and ordinary text files, stay unstaged for review.

SCOPE
  The diff between the index and the working tree is used. Changes already
  staged are left as they are. Untracked source and text files are not part of
  git diff; untracked package files are staged.

EXIT CODE
  0  the command completed, skipped changes are reported
  1  git failed or the current folder is not a repository";
