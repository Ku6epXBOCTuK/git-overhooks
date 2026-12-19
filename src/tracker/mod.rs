use std::{path::Path, time::Duration};

use serde::{Deserialize, Serialize};
use tracing::debug;

use goh_core::{
    AppPaths, CONFIG_FILE,
    config::{Section, read_section},
    git_util,
};

use crate::error::AppError;

const CLIENT: &str = "goh";
const CLIENT_HEADER: &str = "x-xboct-client";
const CLOSE_REASON: &str = "fixed";
// NOTE: the loopback tracker answers at once; a longer wait would stall every
// commit when the tracker is down.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

mod message;
#[cfg(test)]
mod tests;

use message::parse_task_refs;
#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "String")]
struct TrackerUrl(String);

impl TryFrom<String> for TrackerUrl {
    type Error = String;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        let url = raw.trim();
        if url.is_empty() {
            return Err("tracker.url must not be empty".to_string());
        }

        let uri = url
            .parse::<ureq::http::Uri>()
            .map_err(|err| format!("tracker.url is not a valid URL: {err}"))?;
        let scheme = uri.scheme_str().unwrap_or_default();
        if !scheme.eq_ignore_ascii_case("http") {
            return Err("tracker.url must use http://".to_string());
        }
        if uri.authority().is_none() {
            return Err("tracker.url must include a host".to_string());
        }

        Ok(Self(url.to_string()))
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrackerFile {
    #[serde(default)]
    url: Option<TrackerUrl>,
}

#[derive(Debug, Default)]
struct TrackerConfig {
    url: Option<String>,
}

impl TrackerConfig {
    fn load(global: Option<&Path>, project: Option<&Path>) -> Result<Self, AppError> {
        let mut config = Self::default();

        for path in [global, project].into_iter().flatten() {
            if let Some(tracker) = read_section::<TrackerFile>(path, Section::Tracker)?
                && let Some(url) = tracker.url
            {
                config.url = Some(url.0);
            }
        }

        Ok(config)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
enum TaskRef {
    Number(u64),
    Key(String),
}

#[derive(Debug, Serialize)]
struct HookPayload<'a> {
    remote: &'a str,
    tasks: &'a [TaskRef],
    reason: &'a str,
}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    message: String,
}

#[derive(Debug, Deserialize)]
struct HookSummary {
    items: Vec<HookItem>,
    succeeded: usize,
    failed: usize,
}

#[derive(Debug, Deserialize)]
struct HookItem {
    id: Option<String>,
    ok: bool,
    error: Option<HookFailure>,
}

#[derive(Debug, Deserialize)]
struct HookFailure {
    message: String,
}

fn tracker_error(url: &str, detail: impl Into<String>) -> AppError {
    AppError::Tracker {
        url: url.to_string(),
        detail: detail.into(),
    }
}

pub(crate) fn run(root: &Path, app: &AppPaths) -> Result<(), AppError> {
    let global = app.dir().join(CONFIG_FILE);
    let project = root.join(CONFIG_FILE);
    let config = TrackerConfig::load(Some(&global), Some(&project))?;
    let Some(url) = config.url else {
        debug!("tracker.url is not set; closing tasks skipped");
        return Ok(());
    };

    let lines = git_util::git(root, &["log", "-1", "--format=%B"])?;
    let message = lines.join("\n");
    let tasks = parse_task_refs(&message);
    if tasks.is_empty() {
        return Ok(());
    }

    let remote = git_util::git_config(root, "remote.origin.url")?
        .ok_or_else(|| tracker_error(&url, "cannot close tasks: remote.origin.url is not set"))?;

    send(&url, &remote, &tasks)
}

fn send(url: &str, remote: &str, tasks: &[TaskRef]) -> Result<(), AppError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .http_status_as_error(false)
        .build()
        .into();
    let payload = HookPayload {
        remote,
        tasks,
        reason: CLOSE_REASON,
    };

    let mut response = agent
        .post(url)
        .header(CLIENT_HEADER, CLIENT)
        .send_json(&payload)
        .map_err(|err| tracker_error(url, format!("POST failed: {err}")))?;
    let status = response.status();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| tracker_error(url, format!("cannot read response: {err}")))?;

    if !status.is_success() {
        return Err(tracker_error(
            url,
            http_error_detail(status.as_u16(), &body),
        ));
    }

    let summary: HookSummary = serde_json::from_str(&body)
        .map_err(|err| tracker_error(url, format!("invalid response: {err}")))?;
    check_summary(url, tasks.len(), &summary)
}

fn http_error_detail(status: u16, body: &str) -> String {
    let detail = match serde_json::from_str::<ErrorBody>(body) {
        Ok(error) => error.message,
        Err(_) => body.trim().to_string(),
    };
    if detail.is_empty() {
        format!("server returned HTTP {status}")
    } else {
        format!("server returned HTTP {status}: {detail}")
    }
}

fn check_summary(url: &str, expected: usize, summary: &HookSummary) -> Result<(), AppError> {
    if summary.items.len() != expected || summary.succeeded + summary.failed != expected {
        return Err(tracker_error(
            url,
            format!(
                "unexpected response: got {} of {} task results",
                summary.items.len(),
                expected
            ),
        ));
    }

    let failures: Vec<String> = summary
        .items
        .iter()
        .filter(|item| !item.ok)
        .map(|item| {
            let id = item.id.as_deref().unwrap_or("task");
            let message = item
                .error
                .as_ref()
                .map_or("no error message", |error| error.message.as_str());
            format!("{id}: {message}")
        })
        .collect();

    if failures.is_empty() && summary.failed == 0 {
        return Ok(());
    }
    if failures.is_empty() {
        return Err(tracker_error(
            url,
            format!("server reported {} failed tasks", summary.failed),
        ));
    }

    Err(tracker_error(
        url,
        format!("failed to close tasks: {}", failures.join("; ")),
    ))
}
