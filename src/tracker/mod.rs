use std::{collections::BTreeMap, ffi::OsStr, fmt, net::IpAddr, path::Path, time::Duration};

use serde::{Deserialize, Serialize};
use toml_edit::DocumentMut;
use tracing::debug;

use goh_core::{
    AppPaths, CONFIG_FILE,
    config::{Section, read_section},
    git_util,
};

use crate::{error::AppError, repo_key::token_key};

const CLIENT: &str = "goh";
const CLIENT_HEADER: &str = "x-xboct-client";
const CLOSE_REASON: &str = "fixed";
const TOKEN_ENV: &str = "XBOCT_LOG_HOOK_TOKEN";
const CREDENTIALS_FILE: &str = "credentials.toml";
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

impl TrackerUrl {
    fn as_str(&self) -> &str {
        &self.0
    }
}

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
        let http = scheme.eq_ignore_ascii_case("http");
        let https = scheme.eq_ignore_ascii_case("https");

        if !http && !https {
            return Err("tracker.url must use http:// or https://".to_string());
        }

        let Some(authority) = uri.authority() else {
            return Err("tracker.url must include a host".to_string());
        };

        if http && !is_loopback(authority.host()) {
            return Err("tracker.url must use https:// for a non-loopback host".to_string());
        }

        Ok(Self(url.to_string()))
    }
}

fn is_loopback(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }

    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrackerFile {
    #[serde(default)]
    url: Option<TrackerUrl>,
}

#[derive(Debug, Default)]
struct TrackerConfig {
    url: Option<TrackerUrl>,
}

impl TrackerConfig {
    fn load(global: &Path, project: &Path) -> Result<Self, AppError> {
        #[derive(Deserialize)]
        struct ProjectTracker {}

        if read_section::<ProjectTracker>(project, Section::Tracker)?.is_some() {
            return Err(AppError::Config {
                path: format!("{} [tracker]", project.display()),
                message: format!(
                    "tracker settings belong in the user config {}; remove [tracker] from the repository config",
                    global.display()
                ),
            });
        }

        let file = read_section::<TrackerFile>(global, Section::Tracker)?;
        Ok(Self {
            url: file.and_then(|tracker| tracker.url),
        })
    }
}

#[derive(Clone)]
struct HookToken(String);

impl HookToken {
    fn parse(raw: &str) -> Result<Self, &'static str> {
        if raw.is_empty() {
            return Err("must not be empty");
        }

        if !raw.bytes().all(|byte| (0x21..=0x7e).contains(&byte)) {
            return Err("must contain only visible ASCII characters without spaces");
        }

        Ok(Self(raw.to_string()))
    }

    fn expose(&self) -> &str {
        &self.0
    }

    fn redact(&self, text: &str) -> String {
        text.replace(&self.0, "<redacted>")
    }
}

impl fmt::Debug for HookToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<redacted>")
    }
}

#[derive(Debug, Default)]
struct CredentialStore {
    tokens: BTreeMap<String, HookToken>,
}

impl CredentialStore {
    fn load(path: &Path) -> Result<Self, AppError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(AppError::Access {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };
        Self::parse(path, &text)
    }

    fn parse(path: &Path, text: &str) -> Result<Self, AppError> {
        let document = text
            .parse::<DocumentMut>()
            .map_err(|err| config_error(path, syntax_message(text, &err)))?;
        let root = document.as_table();

        if root.iter().any(|(key, _)| key != "tracker") {
            return Err(config_error(
                path,
                "unknown top-level key; expected [tracker.tokens]",
            ));
        }

        let Some(tracker) = root.get("tracker") else {
            return Ok(Self::default());
        };
        let Some(tracker) = tracker.as_table_like() else {
            return Err(config_error(path, "[tracker] must be a table"));
        };

        if tracker.iter().any(|(key, _)| key != "tokens") {
            return Err(config_error(
                path,
                "unknown key in [tracker]; expected [tracker.tokens]",
            ));
        }

        let Some(tokens) = tracker.get("tokens") else {
            return Ok(Self::default());
        };
        let Some(tokens) = tokens.as_table_like() else {
            return Err(config_error(path, "[tracker.tokens] must be a table"));
        };

        let mut store = Self::default();

        for (raw_key, item) in tokens.iter() {
            let Some(key) = token_key(raw_key) else {
                return Err(config_error(
                    path,
                    "a [tracker.tokens] key must be a repository host/owner/name",
                ));
            };

            if store.tokens.contains_key(&key) {
                return Err(config_error(
                    path,
                    format!("duplicate token for repository {key}"),
                ));
            }

            let Some(raw_token) = item.as_str() else {
                return Err(config_error(
                    path,
                    format!("token for repository {key} must be a string"),
                ));
            };
            let token = HookToken::parse(raw_token).map_err(|reason| {
                config_error(path, format!("token for repository {key} {reason}"))
            })?;
            store.tokens.insert(key, token);
        }

        Ok(store)
    }
}

fn config_error(path: &Path, message: impl Into<String>) -> AppError {
    AppError::Config {
        path: path.display().to_string(),
        message: message.into(),
    }
}

fn syntax_message(text: &str, err: &toml_edit::TomlError) -> String {
    let Some(span) = err.span() else {
        return "invalid TOML syntax".to_string();
    };
    let mut offset = span.start.min(text.len());

    while !text.is_char_boundary(offset) {
        offset -= 1;
    }

    let prefix = &text[..offset];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix
        .rsplit('\n')
        .next()
        .map_or(0, |line| line.chars().count())
        + 1;
    format!("invalid TOML syntax at line {line}, column {column}")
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
    let env_token = std::env::var_os(TOKEN_ENV);
    run_with_env(root, app, env_token.as_deref())
}

fn run_with_env(root: &Path, app: &AppPaths, env_token: Option<&OsStr>) -> Result<(), AppError> {
    let global = app.dir().join(CONFIG_FILE);
    let project = root.join(CONFIG_FILE);
    let config = TrackerConfig::load(&global, &project)?;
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

    let remote = git_util::git_config(root, "remote.origin.url")?.ok_or_else(|| {
        tracker_error(
            url.as_str(),
            "cannot close tasks: remote.origin.url is not set",
        )
    })?;
    let token = resolve_token(&url, &remote, app, env_token)?;
    AuthenticatedHook {
        url: &url,
        token: &token,
    }
    .close(&remote, &tasks)
}

fn resolve_token(
    url: &TrackerUrl,
    remote: &str,
    app: &AppPaths,
    env_token: Option<&OsStr>,
) -> Result<HookToken, AppError> {
    if let Some(raw) = env_token {
        let Some(text) = raw.to_str() else {
            return Err(tracker_error(
                url.as_str(),
                format!(
                    "{TOKEN_ENV} is not valid UTF-8; remove it or set a valid project hook token"
                ),
            ));
        };

        if !text.is_empty() {
            return HookToken::parse(text).map_err(|reason| {
                tracker_error(
                    url.as_str(),
                    format!("{TOKEN_ENV} {reason}; remove it or set a valid project hook token"),
                )
            });
        }
    }

    let Some(key) = token_key(remote) else {
        return Err(tracker_error(
            url.as_str(),
            "cannot select a hook token: remote.origin.url is not a host/owner/name repository",
        ));
    };
    let store_path = app.dir().join(CREDENTIALS_FILE);
    let store = CredentialStore::load(&store_path)?;
    store.tokens.get(&key).cloned().ok_or_else(|| {
        tracker_error(
            url.as_str(),
            format!(
                "no project hook token for repository {key}: create one with xboct-log `webhook_tokens_create`, add it under [tracker.tokens] in {} as \"{key}\" = \"...\", or set {TOKEN_ENV}",
                store_path.display()
            ),
        )
    })
}

struct AuthenticatedHook<'a> {
    url: &'a TrackerUrl,
    token: &'a HookToken,
}

impl AuthenticatedHook<'_> {
    fn close(&self, remote: &str, tasks: &[TaskRef]) -> Result<(), AppError> {
        let url = self.url.as_str();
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
        let authorization = format!("Bearer {}", self.token.expose());

        let mut response = agent
            .post(url)
            .header(CLIENT_HEADER, CLIENT)
            .header("Authorization", authorization.as_str())
            .send_json(&payload)
            .map_err(|err| self.error(format!("POST failed: {err}")))?;
        let status = response.status();
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|err| self.error(format!("cannot read response: {err}")))?;

        if !status.is_success() {
            return Err(self.error(http_error_detail(status.as_u16(), &body)));
        }

        let summary: HookSummary = serde_json::from_str(&body)
            .map_err(|err| self.error(format!("invalid response: {err}")))?;
        self.check_summary(tasks.len(), &summary)
    }

    fn error(&self, detail: impl Into<String>) -> AppError {
        let detail = detail.into();
        tracker_error(self.url.as_str(), self.token.redact(&detail))
    }

    fn check_summary(&self, expected: usize, summary: &HookSummary) -> Result<(), AppError> {
        if summary.items.len() != expected || summary.succeeded + summary.failed != expected {
            return Err(self.error(format!(
                "unexpected response: got {} of {} task results",
                summary.items.len(),
                expected
            )));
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
            return Err(self.error(format!("server reported {} failed tasks", summary.failed)));
        }

        Err(self.error(format!("failed to close tasks: {}", failures.join("; "))))
    }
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
