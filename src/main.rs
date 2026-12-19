use std::fs;

use crate::{
    commands::{Cli, run},
    error::{AppError, Exit},
};
use clap::Parser;
use goh_core::AppPaths;
use tracing::info;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::fmt::time::ChronoLocal;

mod commands;
mod common;
mod conventional;
mod error;
mod hooks;
mod hooks_path;
#[cfg(unix)]
mod permissions;
mod repo_key;
mod staging;
mod syntax;
mod tracker;

fn setup() -> Result<AppPaths, AppError> {
    let path = AppPaths::discover()?;
    fs::create_dir_all(path.dir())?;
    Ok(path)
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
