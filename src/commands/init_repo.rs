use crate::{error::AppError, git_util::RepoPaths, hooks::sources};

pub(super) fn command_init_repo() -> Result<(), AppError> {
    sources::init_repo(&RepoPaths::discover()?)
}
