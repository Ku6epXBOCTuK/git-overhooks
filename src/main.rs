use std::fs;

use crate::{
    commands::{Cli, run},
    common::AppPaths,
    error::{AppError, Exit},
};
use clap::Parser;
use tracing::info;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::fmt::time::ChronoLocal;

mod ascii;
mod check;
mod commands;
mod comments;
mod common;
mod config;
mod conventional;
mod error;
mod file_set;
mod format;
mod git_util;
mod hooks;
mod hooks_path;
mod ignore;
#[cfg(unix)]
mod permissions;
mod staging;
mod syntax;
mod tracker;
mod walk;

fn setup() -> Result<AppPaths, AppError> {
    let path = dirs::home_dir().ok_or(AppError::HomeNotFound)?;
    let path = path.join(".config").join("goh");
    fs::create_dir_all(&path)?;

    Ok(AppPaths::new(path))
}

fn main() -> Exit {
    let cli = Cli::parse();

    let log_level = cli.verbosity.tracing_level_filter();

    // NOTE: warnings are user-facing (unknown config keys, broken files), so
    // they must be visible without any flag.
    let log_level = if log_level == LevelFilter::ERROR {
        LevelFilter::WARN
    } else {
        log_level
    };

    // TODO: add env filter
    tracing_subscriber::fmt()
        .with_max_level(log_level)
        .with_timer(ChronoLocal::new("%H:%M:%S".to_string()))
        .with_writer(std::io::stderr)
        .init();

    info!("App started...");

    let app = match setup() {
        Ok(app) => app,
        Err(err) => return Exit(Err(err)),
    };

    run(cli, &app).into()
}
