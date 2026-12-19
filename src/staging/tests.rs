use std::{collections::BTreeMap, path::Path, process::Command};

use crate::{
    staging::{
        classify::TextEdit,
        diff::{Group, groups},
        index::{build_content, stage_accepted},
        plan::plan,
        policy::FilePolicy,
    },
    syntax::Language,
};

#[test]
fn file_policy_routes_manifests_sources_markup_and_text() {
    for file in [
        "Cargo.toml",
        "Cargo.lock",
        "package.json",
        "pnpm-lock.yaml",
        "nested/package.json",
        "uv.lock",
        "go.mod",
    ] {
        assert_eq!(FilePolicy::from_path(file), FilePolicy::WholeFile, "{file}");
    }
    for (language, extension) in Language::extensions() {
        let file = format!("web/app.{extension}");
        let expected = language
            .syntax_family()
            .map_or(FilePolicy::Review, FilePolicy::Source);
        assert_eq!(FilePolicy::from_path(&file), expected, "{file}");
    }
    assert_eq!(FilePolicy::from_path("README.md"), FilePolicy::Review);
    assert_eq!(FilePolicy::from_path("config.toml"), FilePolicy::Review);
}

fn group(diff: &str) -> Group {
    let groups = groups(diff.as_bytes()).unwrap();
    assert_eq!(groups.len(), 1, "{groups:?}");
    groups.into_iter().next().unwrap()
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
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

fn repo(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("goh-staging-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q"]);
    git(&root, &["config", "user.email", "goh@example.com"]);
    git(&root, &["config", "user.name", "goh"]);
    git(&root, &["commit", "-q", "--allow-empty", "-m", "init"]);
    root
}

#[test]
fn build_content_keeps_raw_bytes_and_crlf() {
    assert_eq!(build_content(b"", &[]), Vec::<u8>::new());
    assert_eq!(build_content(b"no-newline", &[]), b"no-newline");
    let raw = b"caf\xe9\r\nnext\n";
    assert_eq!(build_content(raw, &[]), raw);

    let replace = vec![TextEdit {
        old_span: 0..4,
        replacement: "new\r".to_string(),
    }];
    assert_eq!(
        build_content(b"old\r\nkeep\r\n", &replace),
        b"new\r\nkeep\r\n"
    );
}

#[test]
fn apply_rejects_index_changed_after_plan() {
    let root = repo("index-changed");
    let base = "fn run() {\n    foo(a);\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {\n    foo(b);\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let plan = plan(&root).unwrap();
    assert_eq!(plan.summary().accepted, 1);

    let changed = "fn run() {\n    foo(c);\n}\n";
    std::fs::write(root.join("a.rs"), changed).unwrap();
    git(&root, &["add", "a.rs"]);
    let error = plan.apply().unwrap_err();
    assert!(error.to_string().contains("changed since plan"), "{error}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn apply_reports_missing_index_entry() {
    let root = repo("missing-entry");
    let mut accepted = BTreeMap::new();
    accepted.insert(
        "missing.rs".to_string(),
        vec![TextEdit {
            old_span: 0..0,
            replacement: String::new(),
        }],
    );
    let error = stage_accepted(&root, &accepted, &BTreeMap::new()).unwrap_err();
    assert!(
        error.to_string().contains("git ls-files --stage"),
        "{error}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn parses_group_positions() {
    let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -12 +12 @@\n-old\n+new\n";
    let parsed = group(diff);
    assert_eq!(parsed.file, "a.rs");
    assert_eq!(parsed.old_start, 12);
    assert_eq!(parsed.new_start, 12);
    assert_eq!(parsed.removed, ["old"]);
    assert_eq!(parsed.added, ["new"]);
}

#[test]
fn groups_keep_carriage_returns() {
    let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\r\n+new\r\n";
    let parsed = group(diff);
    assert_eq!(parsed.removed, ["old\r"]);
    assert_eq!(parsed.added, ["new\r"]);
}
