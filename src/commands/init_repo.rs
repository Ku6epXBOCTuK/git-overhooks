use crate::{error::AppError, hooks::sources};
use goh_core::git_util::RepoPaths;

pub(super) fn command_init_repo() -> Result<(), AppError> {
    sources::init_repo(&RepoPaths::discover()?)
}
