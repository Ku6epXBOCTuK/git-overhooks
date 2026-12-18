use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use crate::{
    staging::{
        classify::{Change, ChangeKind, classify_group},
        diff::{Group, groups},
        index::{TextEdit, build_content, stage_accepted},
        plan::{StagePlan, plan},
        policy::FilePolicy,
    },
    syntax::{Language, SourceAnalysis, SyntaxFamily},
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

fn replacement(old: &str, new: &str) -> String {
    format!(
        "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-{old}\n+{new}\n"
    )
}

fn stage_changes(old_source: &str, changes: &[Change]) -> String {
    let edits: Vec<TextEdit> = changes
        .iter()
        .map(|change| TextEdit {
            old_span: change.old_span.clone(),
            replacement: change.replacement.clone(),
        })
        .collect();
    String::from_utf8(build_content(old_source.as_bytes(), &edits)).unwrap()
}

fn verdict_text(old: &str, new: &str) -> String {
    let old_source = format!("{old}\n");
    let new_source = format!("{new}\n");
    let pair = SourceAnalysis::parse(&old_source, &new_source, "a.rs", SyntaxFamily::Rust);
    let parsed_group = group(&replacement(old, new));
    let changes = classify_group(&parsed_group, &old_source, &new_source, &pair);
    stage_changes(&old_source, &changes)
}

fn build_plan(root: &Path) -> StagePlan {
    plan(root).unwrap()
}

fn apply_plan(root: &Path) {
    plan(root).unwrap().apply().unwrap();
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

fn staged(root: &Path, path: &str) -> String {
    String::from_utf8(
        Command::new("git")
            .args(["show", &format!(":{path}")])
            .current_dir(root)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
}

fn stage_all(root: &Path) -> String {
    apply_plan(root);
    staged(root, "a.rs")
}

fn staged_after_plan(root: &Path, path: &str) -> String {
    apply_plan(root);
    staged(root, path)
}

mod apply;
mod ast;
mod calls;
mod classify;
mod declarations;
mod fallback;
mod renames;
