use std::{path::Path, time::Duration};

use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::{
    common::{AppPaths, CONFIG_FILE},
    config::read_file,
    error::AppError,
    git_util,
};

const CLIENT: &str = "goh";
const CLIENT_HEADER: &str = "x-xboct-client";
const CLOSE_REASON: &str = "fixed";
// NOTE: the loopback tracker answers at once; a longer wait would stall every
// commit when the tracker is down.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
const DIRECTIVE_WORDS: [&str; 6] = ["closes", "close", "fixes", "fix", "resolves", "resolve"];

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
            if let Some(file) = read_file(path)?
                && let Some(tracker) = file.tracker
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

fn keyword_at(message: &str, index: usize) -> Option<usize> {
    let bytes = message.as_bytes();
    let starts_word = index == 0
        || !matches!(bytes[index - 1], b if b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !starts_word {
        return None;
    }

    for word in DIRECTIVE_WORDS {
        let end = index + word.len();
        if end > bytes.len() || !bytes[index..end].eq_ignore_ascii_case(word.as_bytes()) {
            continue;
        }
        let after_word = bytes.get(end);
        if after_word
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
        {
            continue;
        }
        if after_word.is_some_and(|byte| *byte == b':' || byte.is_ascii_whitespace()) {
            return Some(end);
        }
    }

    None
}

fn number_ref_at(message: &str, start: usize) -> Option<(TaskRef, usize)> {
    let bytes = message.as_bytes();
    let mut end = start + 1;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    if end == start + 1 {
        return None;
    }
    let boundary = bytes.get(end).is_none_or(|byte| {
        !byte.is_ascii_alphanumeric() && *byte != b'_' && *byte != b'-' && *byte != b'#'
    });
    if !boundary {
        return None;
    }
    let number = message
        .get(start + 1..end)?
        .parse::<u64>()
        .ok()
        .filter(|number| *number > 0)?;
    Some((TaskRef::Number(number), end))
}

fn parse_task_id_at(message: &str, start: usize) -> Option<(TaskRef, usize)> {
    let bytes = message.as_bytes();
    if bytes.get(start) == Some(&b'#') {
        return number_ref_at(message, start);
    }
    if !bytes.get(start).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }

    let mut end = start;
    while let Some(byte) = bytes.get(end)
        && (byte.is_ascii_alphanumeric() || *byte == b'-')
    {
        end += 1;
    }
    if bytes.get(end) == Some(&b'#') {
        return None;
    }
    let token = message.get(start..end)?;
    let (prefix, number) = token.rsplit_once('-')?;
    let number = number.parse::<i64>().ok().filter(|number| *number > 0)?;
    let prefix = prefix.to_ascii_uppercase();

    let valid_prefix = match prefix.split_once("-ARCH") {
        Some((base, suffix)) => {
            valid_base(base)
                && !suffix.is_empty()
                && !suffix.starts_with('0')
                && suffix.bytes().all(|byte| byte.is_ascii_digit())
        }
        None => valid_base(&prefix),
    };
    if !valid_prefix {
        return None;
    }

    Some((TaskRef::Key(format!("{prefix}-{number}")), end))
}

fn valid_base(base: &str) -> bool {
    (1..=6).contains(&base.len()) && base.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn skip_spaces_or_tabs(message: &str, mut index: usize) -> usize {
    let bytes = message.as_bytes();
    while bytes
        .get(index)
        .is_some_and(|byte| *byte == b' ' || *byte == b'\t')
    {
        index += 1;
    }
    index
}

fn starts_with_and(bytes: &[u8], index: usize) -> bool {
    let Some(word) = bytes.get(index..index + 3) else {
        return false;
    };
    word.eq_ignore_ascii_case(b"and")
        && !bytes
            .get(index + 3)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
}

fn parse_task_list(message: &str, mut index: usize, tasks: &mut Vec<TaskRef>) -> Option<usize> {
    let bytes = message.as_bytes();
    let mut parsed = false;

    while let Some((task, end)) = parse_task_id_at(message, index) {
        parsed = true;
        if !tasks.contains(&task) {
            tasks.push(task);
        }
        index = skip_spaces_or_tabs(message, end);

        if bytes.get(index) == Some(&b',') {
            index = skip_spaces_or_tabs(message, index + 1);
        } else if starts_with_and(bytes, index) {
            index = skip_spaces_or_tabs(message, index + 3);
        }
    }

    parsed.then_some(index)
}

fn parse_task_refs(message: &str) -> Vec<TaskRef> {
    let mut tasks = Vec::new();
    let bytes = message.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        let Some(after_keyword) = keyword_at(message, index) else {
            index += 1;
            continue;
        };

        let mut next = after_keyword;
        if bytes.get(next) == Some(&b':') {
            next += 1;
        }
        next = skip_spaces_or_tabs(message, next);
        if let Some(consumed) = parse_task_list(message, next, &mut tasks) {
            index = consumed.max(after_keyword);
        } else {
            index = after_keyword;
        }
    }

    tasks
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{ErrorKind, Read, Write},
        net::{SocketAddr, TcpListener, TcpStream},
        path::PathBuf,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        thread::{self, JoinHandle},
        time::Duration,
    };

    use serde_json::{Value, json};

    use super::*;
    use crate::{common::AppPaths, error::AppError, hooks::runner, hooks::sources::HookPaths};

    const CLOSE_MESSAGE: &str = "feat(tracker): close tasks\n\nCloses GOH-3, GOH-4";

    #[derive(Debug, Clone)]
    struct RecordedRequest {
        method: String,
        path: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl RecordedRequest {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        }

        fn json(&self) -> Value {
            serde_json::from_slice(&self.body).unwrap()
        }
    }

    struct TestServer {
        addr: SocketAddr,
        requests: Arc<Mutex<Vec<RecordedRequest>>>,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl TestServer {
        fn start(responses: Vec<(u16, String)>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let thread_requests = Arc::clone(&requests);
            let thread_stop = Arc::clone(&stop);
            let thread = thread::spawn(move || {
                let mut responses = responses.into_iter();
                while !thread_stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            stream.set_nonblocking(false).unwrap();
                            stream
                                .set_read_timeout(Some(Duration::from_secs(5)))
                                .unwrap();
                            let request = read_request(&mut stream);
                            thread_requests.lock().unwrap().push(request);
                            let (status, body) = responses
                                .next()
                                .unwrap_or_else(|| (200, ok_response(&["GOH-3", "GOH-4"])));
                            write_response(&mut stream, status, &body);
                        }
                        Err(err) if err.kind() == ErrorKind::WouldBlock => thread::yield_now(),
                        Err(_) => break,
                    }
                }
            });

            Self {
                addr,
                requests,
                stop,
                thread: Some(thread),
            }
        }

        fn url(&self) -> String {
            format!("http://{}/api/hook", self.addr)
        }

        fn finish(mut self) -> Vec<RecordedRequest> {
            self.shutdown();
            self.requests.lock().unwrap().clone()
        }

        fn shutdown(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    fn read_request(stream: &mut TcpStream) -> RecordedRequest {
        let mut data = Vec::new();
        let mut chunk = [0u8; 1024];
        let header_end = loop {
            let read = stream.read(&mut chunk).unwrap();
            assert!(read > 0, "request ended before the headers");
            data.extend_from_slice(&chunk[..read]);
            if let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n") {
                break position + 4;
            }
        };

        let head = String::from_utf8_lossy(&data[..header_end - 4]).into_owned();
        let mut lines = head.split("\r\n");
        let request_line = lines.next().unwrap();
        let mut request_parts = request_line.split_whitespace();
        let method = request_parts.next().unwrap().to_string();
        let path = request_parts.next().unwrap().to_string();
        let headers: Vec<(String, String)> = lines
            .map(|line| {
                let (name, value) = line.split_once(':').unwrap();
                (name.trim().to_string(), value.trim().to_string())
            })
            .collect();

        let length = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .map_or(0, |(_, value)| value.parse::<usize>().unwrap());
        while data.len() < header_end + length {
            let read = stream.read(&mut chunk).unwrap();
            assert!(read > 0, "request ended before the body");
            data.extend_from_slice(&chunk[..read]);
        }

        RecordedRequest {
            method,
            path,
            headers,
            body: data[header_end..header_end + length].to_vec(),
        }
    }

    fn write_response(stream: &mut TcpStream, status: u16, body: &str) {
        let reason = if status == 200 { "OK" } else { "Error" };
        let response = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
    }

    fn ok_response(ids: &[&str]) -> String {
        let items: Vec<Value> = ids.iter().map(|id| json!({"id": id, "ok": true})).collect();
        json!({"items": items, "succeeded": ids.len(), "failed": 0}).to_string()
    }

    fn partial_failure_response() -> String {
        json!({
            "items": [
                {
                    "id": "GOH-3",
                    "ok": false,
                    "error": {"kind": "not_found", "message": "task GOH-3 not found"}
                },
                {"id": "GOH-4", "ok": true}
            ],
            "succeeded": 1,
            "failed": 1
        })
        .to_string()
    }

    fn error_response(message: &str) -> String {
        json!({"kind": "validation", "message": message}).to_string()
    }

    fn git(root: &Path, args: &[&str]) {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    struct RepoFixture {
        base: PathBuf,
        root: PathBuf,
        app: AppPaths,
    }

    impl RepoFixture {
        fn new(name: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("goh-tracker-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&base);
            let root = base.join("repo");
            let config = base.join("config");
            let no_hooks = base.join("no-hooks");
            for dir in [&root, &config, &no_hooks] {
                fs::create_dir_all(dir).unwrap();
            }
            git(&root, &["init", "-q"]);
            git(&root, &["config", "user.email", "test@example.com"]);
            git(&root, &["config", "user.name", "Test User"]);
            git(
                &root,
                &["config", "core.hooksPath", &no_hooks.to_string_lossy()],
            );

            Self {
                base,
                root,
                app: AppPaths::new(config),
            }
        }

        fn global_config(&self, text: &str) {
            fs::write(self.app.dir().join(CONFIG_FILE), text).unwrap();
        }

        fn project_config(&self, text: &str) {
            fs::write(self.root.join(CONFIG_FILE), text).unwrap();
        }

        fn remote(&self, url: &str) {
            git(&self.root, &["remote", "add", "origin", url]);
        }

        fn commit(&self, message: &str) {
            git(&self.root, &["commit", "--allow-empty", "-m", message]);
        }

        fn add_post_commit_script(&self, name: &str, marker: &Path) {
            let dir = self.app.dir().join("hooks.d").join("post-commit.d");
            fs::create_dir_all(&dir).unwrap();
            let marker = marker.to_string_lossy().replace('\\', "/");
            fs::write(dir.join(name), format!("printf ok > '{marker}'\n")).unwrap();
        }

        fn hook_paths(&self) -> HookPaths {
            HookPaths {
                global: self.app.dir().join("hooks.d"),
                local: None,
                project: None,
                root: Some(self.root.clone()),
                native_hooks: None,
            }
        }

        fn run_post_commit(&self) -> Result<(), AppError> {
            runner::run(&self.hook_paths(), "post-commit", &[], &self.app)
        }
    }

    impl Drop for RepoFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn key(value: &str) -> TaskRef {
        TaskRef::Key(value.to_string())
    }

    fn number(value: u64) -> TaskRef {
        TaskRef::Number(value)
    }

    #[test]
    fn parses_closing_directives_with_full_ids() {
        assert_eq!(
            parse_task_refs("feat: bug (closes GOH-3)"),
            vec![key("GOH-3")]
        );
        assert_eq!(
            parse_task_refs("Fixes goh-3, LOG-152 and GOH-4."),
            vec![key("GOH-3"), key("LOG-152"), key("GOH-4")]
        );
        assert_eq!(
            parse_task_refs("Closes: GOH-3\nResolves GOH-3 and GOH-ARCH1-2"),
            vec![key("GOH-3"), key("GOH-ARCH1-2")]
        );
        assert_eq!(
            parse_task_refs("Closes GOH-3 then fixes nothing, Resolves GOH-4"),
            vec![key("GOH-3"), key("GOH-4")]
        );
    }

    #[test]
    fn parses_closing_directives_with_hash_numbers() {
        assert_eq!(
            parse_task_refs("feat: bug (closes #3, #4)"),
            vec![number(3), number(4)]
        );
        assert_eq!(
            parse_task_refs("Closes #3 and #4, Fixes GOH-5, #6"),
            vec![number(3), number(4), key("GOH-5"), number(6)]
        );
    }

    #[test]
    fn ignores_words_and_tokens_that_are_not_closing_directives() {
        for message in [
            "docs: mention UTF-8 and GOH-3",
            "encloses GOH-3",
            "fix(scope): closes later",
            "Closes GOH-0 and GOH-999999999999999999999",
            "Closes not-an-id and TOOLONG-1",
            "Closes #0, #, #99999999999999999999999999 and #3abc",
            "Closes 3 and 4",
        ] {
            assert_eq!(parse_task_refs(message), Vec::<TaskRef>::new(), "{message}");
        }
    }

    #[test]
    fn hash_number_refs_are_sent_as_json_numbers() {
        let server = TestServer::start(vec![(200, ok_response(&["GOH-3", "GOH-4"]))]);
        let fixture = RepoFixture::new("hash-numbers");
        fixture.project_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
        fixture.remote("git@github.com:acme/goh.git");
        fixture.commit("fix: close numbers\n\nCloses #3, #4");

        let result = fixture.run_post_commit();
        assert!(result.is_ok(), "{result:?}");

        let requests = server.finish();
        assert_eq!(requests.len(), 1, "requests: {requests:?}");
        assert_eq!(
            requests[0].json(),
            json!({
                "remote": "git@github.com:acme/goh.git",
                "tasks": [3, 4],
                "reason": "fixed"
            })
        );
    }

    #[test]
    fn project_tracker_url_overrides_global_url() {
        let server = TestServer::start(vec![(200, ok_response(&["GOH-3", "GOH-4"]))]);
        let fixture = RepoFixture::new("project-url");
        fixture.global_config("[tracker]\nurl = \"http://127.0.0.1:1/api/hook\"\n");
        fixture.project_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
        fixture.remote("git@github.com:acme/goh.git");
        fixture.commit(CLOSE_MESSAGE);

        let result = fixture.run_post_commit();
        assert!(result.is_ok(), "{result:?}");

        let requests = server.finish();
        assert_eq!(requests.len(), 1, "requests: {requests:?}");
        let request = &requests[0];
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/api/hook");
        assert_eq!(request.header("x-xboct-client"), Some("goh"));
        assert!(
            request
                .header("content-type")
                .is_some_and(|value| value.starts_with("application/json")),
            "headers: {:?}",
            request.headers
        );
        assert_eq!(
            request.json(),
            json!({
                "remote": "git@github.com:acme/goh.git",
                "tasks": ["GOH-3", "GOH-4"],
                "reason": "fixed"
            })
        );
    }

    #[test]
    fn global_url_is_used_when_project_has_no_section() {
        let server = TestServer::start(vec![(200, ok_response(&["GOH-3", "GOH-4"]))]);
        let fixture = RepoFixture::new("global-url");
        fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
        fixture.remote("git@github.com:acme/goh.git");
        fixture.commit(CLOSE_MESSAGE);

        let result = fixture.run_post_commit();
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(server.finish().len(), 1);
    }

    #[test]
    fn no_url_or_no_directives_sends_no_request() {
        let server = TestServer::start(vec![]);
        let fixture = RepoFixture::new("no-request");
        fixture.project_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
        fixture.remote("git@github.com:acme/goh.git");
        fixture.commit("chore: mention GOH-3 only");

        let result = fixture.run_post_commit();
        assert!(result.is_ok(), "{result:?}");
        assert!(server.finish().is_empty());

        let fixture = RepoFixture::new("no-url");
        fixture.remote("git@github.com:acme/goh.git");
        fixture.commit(CLOSE_MESSAGE);
        let result = fixture.run_post_commit();
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn partial_failure_reports_each_failed_task() {
        let server = TestServer::start(vec![(200, partial_failure_response())]);
        let fixture = RepoFixture::new("partial-failure");
        fixture.project_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
        fixture.remote("git@github.com:acme/goh.git");
        fixture.commit(CLOSE_MESSAGE);

        let error = run(&fixture.root, &fixture.app).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("GOH-3: task GOH-3 not found"), "{message}");
        assert!(!message.contains("GOH-4:"), "{message}");
        assert_eq!(server.finish().len(), 1);
    }

    #[test]
    fn server_error_reports_status_and_message_and_chain_continues() {
        let body = error_response("task GOH-3 does not belong to project GOH");
        let server = TestServer::start(vec![(400, body.clone()), (400, body)]);
        let fixture = RepoFixture::new("server-error");
        fixture.project_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
        fixture.remote("git@github.com:acme/goh.git");
        fixture.commit(CLOSE_MESSAGE);

        let error = run(&fixture.root, &fixture.app).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("server returned HTTP 400"), "{message}");
        assert!(
            message.contains("task GOH-3 does not belong to project GOH"),
            "{message}"
        );

        let marker = fixture.base.join("post-commit-ran");
        fixture.add_post_commit_script("01-after.sh", &marker);
        let result = fixture.run_post_commit();
        assert!(result.is_ok(), "{result:?}");
        assert!(marker.is_file(), "post-commit chain stopped");
        assert_eq!(server.finish().len(), 2);
    }

    #[test]
    fn unavailable_tracker_does_not_break_post_commit_chain() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let fixture = RepoFixture::new("unavailable");
        fixture.project_config(&format!(
            "[tracker]\nurl = \"http://127.0.0.1:{port}/api/hook\"\n"
        ));
        fixture.remote("git@github.com:acme/goh.git");
        fixture.commit(CLOSE_MESSAGE);

        let error = run(&fixture.root, &fixture.app).unwrap_err();
        assert!(error.to_string().contains("POST failed"), "{error}");

        let marker = fixture.base.join("post-commit-ran");
        fixture.add_post_commit_script("01-after.sh", &marker);
        let result = fixture.run_post_commit();
        assert!(result.is_ok(), "{result:?}");
        assert!(marker.is_file(), "post-commit chain stopped");
    }

    #[test]
    fn missing_origin_remote_is_reported() {
        let server = TestServer::start(vec![]);
        let fixture = RepoFixture::new("no-remote");
        fixture.project_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
        fixture.commit(CLOSE_MESSAGE);

        let error = run(&fixture.root, &fixture.app).unwrap_err();
        assert!(
            error.to_string().contains("remote.origin.url is not set"),
            "{error}"
        );
        assert!(server.finish().is_empty());
    }

    #[test]
    fn invalid_tracker_url_is_a_config_error() {
        let path =
            std::env::temp_dir().join(format!("goh-tracker-invalid-{}.toml", std::process::id()));
        fs::write(&path, "[tracker]\nurl = \"ftp://127.0.0.1/hook\"\n").unwrap();

        let error = TrackerConfig::load(Some(&path), None).unwrap_err();
        assert!(error.to_string().contains("http://"), "{error}");

        fs::write(&path, "[tracker]\nurl = \"127.0.0.1:45882\"\n").unwrap();
        let error = TrackerConfig::load(Some(&path), None).unwrap_err();
        assert!(error.to_string().contains("must use http://"), "{error}");

        fs::write(&path, "[tracker]\nurl = \"http://[bad\"\n").unwrap();
        let error = TrackerConfig::load(Some(&path), None).unwrap_err();
        assert!(error.to_string().contains("not a valid URL"), "{error}");

        let _ = fs::remove_file(&path);
    }
}
