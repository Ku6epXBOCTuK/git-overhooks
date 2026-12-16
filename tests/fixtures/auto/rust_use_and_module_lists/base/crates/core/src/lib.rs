#![deny(unsafe_code)]

pub mod activity;
pub mod documents;
mod generated_descriptions {
    include!("generated.rs");
}

pub use generated_descriptions::*;
pub use error::{AppError, AppErrorKind, ConflictReason, ErrorStatus, Result, require_version};
pub use tasks::{
    close_task, create_task, get_task, resolve_task_id, resolve_task_id_any,
    resolve_task_id_any_str, resolve_task_id_str, task_options,
};