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
