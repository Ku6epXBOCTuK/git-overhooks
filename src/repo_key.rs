use std::path::Path;

use crate::error::AppError;
use goh_core::git_util;

use crate::hooks::WILDCARD;

pub(crate) fn repo_key(root: &Path) -> String {
    let remote = git_util::git_config(root, "remote.origin.url")
        .ok()
        .flatten();

    remote
        .as_deref()
        .and_then(normalize_remote)
        .unwrap_or_else(|| path_key(root))
}

pub(crate) fn normalize_key(raw: &str) -> String {
    let raw = raw.trim();
    normalize_remote(raw).unwrap_or_else(|| {
        let path = Path::new(raw);

        if raw.contains('/') || raw.contains('\\') {
            path_key(path)
        } else {
            raw.trim_end_matches('/').to_string()
        }
    })
}

/// NOTE: the key is host/owner/name for a remote and an absolute path for a
/// repository without one, so a rule matches the same clone after a move only
/// when the remote is set.
pub(crate) fn normalize_remote(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_end_matches('/');
    let raw = raw.strip_suffix(".git").unwrap_or(raw);

    if !raw.contains("://") {
        let (host, path) = raw.split_once(':')?;

        if !host.contains('@') {
            return None;
        }

        let host = host.rsplit('@').next().unwrap_or(host);
        return join_key(host, path);
    }

    let (scheme, rest) = raw.split_once("://")?;

    if scheme.eq_ignore_ascii_case("file") {
        return None;
    }

    let (authority, path) = rest.split_once('/')?;
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = host.split(':').next().unwrap_or(host);
    join_key(host, path)
}

pub(crate) fn token_key(raw: &str) -> Option<String> {
    let key = normalize_remote(raw).or_else(|| canonical_key(raw))?;
    Some(key.to_ascii_lowercase())
}

fn canonical_key(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_end_matches('/');

    if raw.is_empty()
        || raw.contains("://")
        || raw.contains('\\')
        || raw.contains('@')
        || raw.contains(':')
    {
        return None;
    }

    let (host, path) = raw.split_once('/')?;
    let path = path.trim_matches('/');

    if host.is_empty() || path.is_empty() {
        return None;
    }

    if !host
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_'))
    {
        return None;
    }

    if host.starts_with('.') || host.starts_with('-') || host.ends_with('.') || host.ends_with('-')
    {
        return None;
    }

    Some(format!("{host}/{path}"))
}

fn join_key(host: &str, path: &str) -> Option<String> {
    let path = path.trim_matches('/');

    if host.is_empty() || path.is_empty() {
        return None;
    }

    Some(format!("{}/{}", host.to_ascii_lowercase(), path))
}

pub(crate) fn path_key(path: &Path) -> String {
    dunce::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

/// NOTE: the key covers everything below the folder, not the folder itself:
/// a repository rooted exactly there is ignored by its own key instead.
pub(crate) fn folder_key(path: &Path) -> Result<String, AppError> {
    let path = dunce::canonicalize(path)
        .map_err(|_| AppError::InvalidArgument(format!("folder not found: {}", path.display())))?;
    let path = path.to_string_lossy().replace('\\', "/");
    let path = path.trim_end_matches('/');

    Ok(format!("{path}/{WILDCARD}"))
}
