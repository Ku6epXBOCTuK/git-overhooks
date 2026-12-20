use std::{
    fs,
    path::{Path, PathBuf},
};

use toml_edit::{DocumentMut, Item, Table, value};

use crate::error::AppError;
use goh_core::{
    Error,
    config::{Section, read_section},
};

use super::HooksPathFile;

fn read_document(path: &Path) -> Result<Option<DocumentMut>, AppError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };

    text.parse::<DocumentMut>()
        .map(Some)
        .map_err(|err| AppError::Config {
            path: path.display().to_string(),
            message: err.to_string(),
        })
}

pub(super) fn save_previous_at(config: &Path, path: &Path) -> Result<(), AppError> {
    let mut document = read_document(config)?.unwrap_or_else(DocumentMut::new);
    let mut section = Table::new();
    section.insert("previous", value(path.to_string_lossy().into_owned()));
    document["hooks_path"] = Item::Table(section);
    fs::write(config, document.to_string())?;
    Ok(())
}

pub(super) fn read_previous_at(config: &Path) -> Result<Option<PathBuf>, Error> {
    let Some(previous) = read_section::<HooksPathFile>(config, Section::HooksPath)?
        .and_then(|section| section.previous)
        .filter(|previous| !previous.trim().is_empty())
    else {
        return Ok(None);
    };

    Ok(Some(PathBuf::from(previous)))
}

pub(super) fn clear_previous_at(config: &Path) -> Result<(), AppError> {
    let Some(mut document) = read_document(config)? else {
        return Ok(());
    };

    if let Some(table) = document
        .get_mut("hooks_path")
        .and_then(|item| item.as_table_mut())
    {
        table.remove("previous");

        if table.iter().next().is_none() {
            document.as_table_mut().remove("hooks_path");
        }

        fs::write(config, document.to_string())?;
    }

    Ok(())
}
