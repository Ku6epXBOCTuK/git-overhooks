use std::{
    ffi::OsStr,
    fmt::Write as _,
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
const TEST_TOKEN: &str = "test-hook-token";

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

fn assert_authorized(request: &RecordedRequest, token: &str) {
    let expected = format!("Bearer {token}");
    assert_eq!(
        request.header("authorization"),
        Some(expected.as_str()),
        "headers: {:?}",
        request.headers
    );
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
        let base = std::env::temp_dir().join(format!("goh-tracker-{name}-{}", std::process::id()));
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

    fn credentials(&self, entries: &[(&str, &str)]) {
        let mut text = String::from("[tracker.tokens]\n");

        for (key, token) in entries {
            writeln!(text, "{key:?} = {token:?}").unwrap();
        }

        self.credentials_raw(&text);
    }

    fn credentials_raw(&self, text: &str) {
        fs::write(self.app.dir().join(CREDENTIALS_FILE), text).unwrap();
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

    fn close(&self) -> Result<(), AppError> {
        run_with_env(&self.root, &self.app, None)
    }

    fn close_with_env(&self, token: &str) -> Result<(), AppError> {
        run_with_env(&self.root, &self.app, Some(OsStr::new(token)))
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

#[test]
fn hash_number_refs_are_sent_as_json_numbers() {
    let server = TestServer::start(vec![(200, ok_response(&["GOH-3", "GOH-4"]))]);
    let fixture = RepoFixture::new("hash-numbers");
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.credentials(&[("github.com/acme/goh", TEST_TOKEN)]);
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit("fix: close numbers\n\nCloses #3, #4");

    let result = fixture.close();
    assert!(result.is_ok(), "{result:?}");

    let requests = server.finish();
    assert_eq!(requests.len(), 1, "requests: {requests:?}");
    assert_authorized(&requests[0], TEST_TOKEN);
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
fn request_sends_authorization_and_client_headers() {
    let server = TestServer::start(vec![(200, ok_response(&["GOH-3", "GOH-4"]))]);
    let fixture = RepoFixture::new("headers");
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.credentials(&[("github.com/acme/goh", TEST_TOKEN)]);
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let result = fixture.close();
    assert!(result.is_ok(), "{result:?}");

    let requests = server.finish();
    assert_eq!(requests.len(), 1, "requests: {requests:?}");
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/api/hook");
    assert_eq!(request.header("x-xboct-client"), Some("goh"));
    assert_authorized(request, TEST_TOKEN);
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
fn project_tracker_section_is_rejected() {
    let server = TestServer::start(vec![]);
    let fixture = RepoFixture::new("project-tracker");
    fixture.project_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.credentials(&[("github.com/acme/goh", TEST_TOKEN)]);
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let error = fixture.close().unwrap_err();
    let message = error.to_string();
    assert!(message.contains("belong in the user config"), "{message}");
    assert!(message.contains("remove [tracker]"), "{message}");
    assert!(server.finish().is_empty());
}

#[test]
fn credentials_select_the_token_of_the_repository() {
    let server = TestServer::start(vec![
        (200, ok_response(&["GOH-3", "GOH-4"])),
        (200, ok_response(&["GOH-3", "GOH-4"])),
    ]);
    let alpha = RepoFixture::new("per-repo-alpha");
    alpha.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    alpha.credentials(&[
        ("github.com/acme/alpha", "token-alpha"),
        ("git@github.com:acme/beta.git", "token-beta"),
    ]);
    alpha.remote("https://github.com/Acme/Alpha.git");
    alpha.commit(CLOSE_MESSAGE);
    let result = alpha.close();
    assert!(result.is_ok(), "{result:?}");

    let beta = RepoFixture::new("per-repo-beta");
    beta.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    beta.credentials(&[
        ("github.com/acme/alpha", "token-alpha"),
        ("git@github.com:acme/beta.git", "token-beta"),
    ]);
    beta.remote("git@github.com:acme/beta.git");
    beta.commit(CLOSE_MESSAGE);
    let result = beta.close();
    assert!(result.is_ok(), "{result:?}");

    let requests = server.finish();
    assert_eq!(requests.len(), 2, "requests: {requests:?}");
    assert_authorized(&requests[0], "token-alpha");
    assert_authorized(&requests[1], "token-beta");
}

#[test]
fn environment_token_overrides_the_credentials_file() {
    let server = TestServer::start(vec![
        (200, ok_response(&["GOH-3", "GOH-4"])),
        (200, ok_response(&["GOH-3", "GOH-4"])),
    ]);
    let fixture = RepoFixture::new("env-override");
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.credentials(&[("github.com/acme/goh", "file-token")]);
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let result = fixture.close_with_env("env-token");
    assert!(result.is_ok(), "{result:?}");

    let only_env = RepoFixture::new("env-only");
    only_env.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    only_env.remote("git@github.com:acme/goh.git");
    only_env.commit(CLOSE_MESSAGE);
    let result = only_env.close_with_env("env-token");
    assert!(result.is_ok(), "{result:?}");

    let requests = server.finish();
    assert_eq!(requests.len(), 2, "requests: {requests:?}");
    assert_authorized(&requests[0], "env-token");
    assert_authorized(&requests[1], "env-token");
}

#[test]
fn missing_token_reports_setup_without_sending_a_request() {
    let server = TestServer::start(vec![]);
    let fixture = RepoFixture::new("missing-token");
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let error = fixture.close().unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("no project hook token for repository github.com/acme/goh"),
        "{message}"
    );
    assert!(message.contains("credentials.toml"), "{message}");
    assert!(message.contains("XBOCT_LOG_HOOK_TOKEN"), "{message}");
    assert!(server.finish().is_empty());
}

#[test]
fn invalid_environment_token_is_reported_without_its_value() {
    let server = TestServer::start(vec![]);
    let fixture = RepoFixture::new("invalid-env");
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.credentials(&[("github.com/acme/goh", TEST_TOKEN)]);
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let error = fixture.close_with_env("invalid env token").unwrap_err();
    let message = error.to_string();
    assert!(message.contains("XBOCT_LOG_HOOK_TOKEN"), "{message}");
    assert!(!message.contains("invalid env token"), "{message}");
    assert!(server.finish().is_empty());
}

#[test]
fn malformed_credentials_do_not_reveal_tokens() {
    let server = TestServer::start(vec![]);
    let fixture = RepoFixture::new("malformed-credentials");
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.credentials_raw("[tracker.tokens]\n\"github.com/acme/goh\" = \"super-secret");
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let error = fixture.close().unwrap_err();
    let message = error.to_string();
    assert!(message.contains("invalid TOML syntax"), "{message}");
    assert!(!message.contains("super-secret"), "{message}");
    assert!(server.finish().is_empty());
}

#[test]
fn duplicate_credentials_are_rejected() {
    let server = TestServer::start(vec![]);
    let fixture = RepoFixture::new("duplicate-credentials");
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.credentials_raw(
        "[tracker.tokens]\n\"github.com/acme/goh\" = \"one-secret\"\n\"git@github.com:acme/goh.git\" = \"two-secret\"\n",
    );
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let error = fixture.close().unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("duplicate token for repository github.com/acme/goh"),
        "{message}"
    );
    assert!(!message.contains("one-secret"), "{message}");
    assert!(!message.contains("two-secret"), "{message}");
    assert!(server.finish().is_empty());
}

#[test]
fn server_error_redacts_an_echoed_token() {
    let token = "echoed-secret";
    let body = error_response(&format!("invalid token {token}"));
    let server = TestServer::start(vec![(401, body)]);
    let fixture = RepoFixture::new("server-redaction");
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.credentials(&[("github.com/acme/goh", token)]);
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let error = fixture.close().unwrap_err();
    let message = error.to_string();
    assert!(message.contains("server returned HTTP 401"), "{message}");
    assert!(message.contains("<redacted>"), "{message}");
    assert!(!message.contains(token), "{message}");
    assert_eq!(server.finish().len(), 1);
}

#[test]
fn debug_of_a_token_does_not_reveal_it() {
    let token = HookToken::parse("secret-debug-value").unwrap();
    let rendered = format!("{token:?}");
    assert!(!rendered.contains("secret-debug-value"), "{rendered}");
}

#[test]
fn no_url_or_no_directives_sends_no_request() {
    let server = TestServer::start(vec![]);

    let no_url = RepoFixture::new("no-url");
    no_url.remote("git@github.com:acme/goh.git");
    no_url.commit(CLOSE_MESSAGE);
    let result = no_url.close();
    assert!(result.is_ok(), "{result:?}");

    let no_directives = RepoFixture::new("no-directives");
    no_directives.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    no_directives.remote("git@github.com:acme/goh.git");
    no_directives.commit("chore: mention GOH-3 only");
    let result = no_directives.close();
    assert!(result.is_ok(), "{result:?}");

    assert!(server.finish().is_empty());
}

#[test]
fn partial_failure_reports_each_failed_task() {
    let server = TestServer::start(vec![(200, partial_failure_response())]);
    let fixture = RepoFixture::new("partial-failure");
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.credentials(&[("github.com/acme/goh", TEST_TOKEN)]);
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let error = fixture.close().unwrap_err();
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
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.credentials(&[("github.com/acme/goh", TEST_TOKEN)]);
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let error = fixture.close().unwrap_err();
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
    fixture.global_config(&format!(
        "[tracker]\nurl = \"http://127.0.0.1:{port}/api/hook\"\n"
    ));
    fixture.credentials(&[("github.com/acme/goh", TEST_TOKEN)]);
    fixture.remote("git@github.com:acme/goh.git");
    fixture.commit(CLOSE_MESSAGE);

    let error = fixture.close().unwrap_err();
    let message = error.to_string();
    assert!(message.contains("POST failed"), "{error}");
    assert!(!message.contains(TEST_TOKEN), "{message}");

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
    fixture.global_config(&format!("[tracker]\nurl = \"{}\"\n", server.url()));
    fixture.commit(CLOSE_MESSAGE);

    let error = fixture.close().unwrap_err();
    assert!(
        error.to_string().contains("remote.origin.url is not set"),
        "{error}"
    );
    assert!(server.finish().is_empty());
}

#[test]
fn tracker_url_must_be_secure_or_loopback_http() {
    let dir = std::env::temp_dir().join(format!("goh-tracker-url-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let global = dir.join("goh.toml");
    let project = dir.join("missing-repo.toml");

    let load = |text: &str| {
        fs::write(&global, text).unwrap();
        TrackerConfig::load(&global, &project)
    };

    let error = load("[tracker]\nurl = \"ftp://127.0.0.1/hook\"\n").unwrap_err();
    assert!(error.to_string().contains("http:// or https://"), "{error}");

    let error = load("[tracker]\nurl = \"127.0.0.1:45882\"\n").unwrap_err();
    assert!(error.to_string().contains("http"), "{error}");

    let error = load("[tracker]\nurl = \"http://[bad\"\n").unwrap_err();
    assert!(error.to_string().contains("not a valid URL"), "{error}");

    let error = load("[tracker]\nurl = \"http://192.168.1.10:45883/api/hook\"\n").unwrap_err();
    assert!(error.to_string().contains("https://"), "{error}");

    let error = load("[tracker]\nurl = \"http://example.com/api/hook\"\n").unwrap_err();
    assert!(error.to_string().contains("https://"), "{error}");

    for url in [
        "http://localhost:45883/api/hook",
        "http://127.0.0.1:45883/api/hook",
        "http://[::1]:45883/api/hook",
        "https://tracker.example/api/hook",
    ] {
        load(&format!("[tracker]\nurl = \"{url}\"\n")).unwrap();
    }

    let error = load("[tracker]\nurl = \"\"\n").unwrap_err();
    assert!(error.to_string().contains("must not be empty"), "{error}");

    let _ = fs::remove_dir_all(&dir);
}
