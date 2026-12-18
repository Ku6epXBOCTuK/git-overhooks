use super::*;
use crate::hooks::{self, Builtin, Check};
use std::fs;
use std::path::PathBuf;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir.join(CONFIG_FILE)
}

#[test]
fn ignore_adds_an_entry_and_keeps_comments() {
    let path = temp("goh-ignore-write-1");
    fs::write(&path, "[comments]\nmax_lines = 3\n").unwrap();

    ignore_in(&path, "github.com/acme/tool", &[Check::Format.into()]).unwrap();

    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("[comments]"), "{text}");
    assert!(text.contains("github.com/acme/tool"), "{text}");
    assert!(text.contains("format"), "{text}");

    let doc = read_doc(&path).unwrap();
    let repos = doc["hooks"]["repos"].as_table().unwrap();
    assert_eq!(values(&repos["github.com/acme/tool"]), vec!["format"]);
}

#[test]
fn ignore_without_checks_writes_the_wildcard() {
    let path = temp("goh-ignore-write-2");
    ignore_in(&path, "github.com/acme/tool", &[]).unwrap();

    let doc = read_doc(&path).unwrap();
    let repos = doc["hooks"]["repos"].as_table().unwrap();
    assert_eq!(values(&repos["github.com/acme/tool"]), vec!["*"]);
}

#[test]
fn ignore_merges_with_an_existing_entry() {
    let path = temp("goh-ignore-write-3");
    ignore_in(&path, "github.com/acme/tool", &[Check::Format.into()]).unwrap();
    ignore_in(&path, "github.com/acme/tool", &[Check::Comments.into()]).unwrap();

    let doc = read_doc(&path).unwrap();
    let repos = doc["hooks"]["repos"].as_table().unwrap();
    assert_eq!(
        values(&repos["github.com/acme/tool"]),
        vec!["format", "comments"]
    );
}

#[test]
fn unignore_removes_one_check_and_keeps_the_rest() {
    let path = temp("goh-ignore-write-4");
    ignore_in(
        &path,
        "github.com/acme/tool",
        &[Check::Format.into(), Check::Comments.into()],
    )
    .unwrap();

    let left = unignore_in(&path, "github.com/acme/tool", &[Check::Format.into()]).unwrap();
    assert_eq!(left, vec![Builtin::from(Check::Comments)]);

    let doc = read_doc(&path).unwrap();
    let repos = doc["hooks"]["repos"].as_table().unwrap();
    assert_eq!(values(&repos["github.com/acme/tool"]), vec!["comments"]);
}

#[test]
fn unignore_without_checks_removes_the_entry_and_the_table() {
    let path = temp("goh-ignore-write-5");
    fs::write(&path, "[comments]\nmax_lines = 3\n").unwrap();
    ignore_in(&path, "github.com/acme/tool", &[]).unwrap();

    unignore_in(&path, "github.com/acme/tool", &[]).unwrap();

    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("hooks"), "{text}");
    assert!(text.contains("[comments]"), "{text}");
}

#[test]
fn unignore_specific_check_of_wildcard_is_an_error() {
    let path = temp("goh-ignore-write-9");
    ignore_in(&path, "github.com/acme/tool", &[]).unwrap();

    let err = unignore_in(&path, "github.com/acme/tool", &[Check::Format.into()]).unwrap_err();
    assert!(err.to_string().contains("without names"), "{err}");

    let doc = read_doc(&path).unwrap();
    let repos = doc["hooks"]["repos"].as_table().unwrap();
    assert_eq!(values(&repos["github.com/acme/tool"]), vec!["*"]);
}

#[test]
fn unignore_of_an_unknown_repo_is_an_error() {
    let path = temp("goh-ignore-write-6");
    let err = unignore_in(&path, "github.com/acme/tool", &[]).unwrap_err();
    assert!(err.to_string().contains("not ignored"), "{err}");
}

#[test]
fn broken_file_is_an_error() {
    let path = temp("goh-ignore-write-7");
    fs::write(&path, "[hooks\n").unwrap();
    assert!(ignore_in(&path, "github.com/acme/tool", &[]).is_err());
}

#[test]
fn folder_rule_is_written_and_removed() {
    let path = temp("goh-ignore-write-8");
    let folder = std::env::temp_dir().join(format!("goh-ignore-folder-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let key = hooks::folder_key(&folder).unwrap();

    ignore_in(&path, &key, &[Check::Format.into()]).unwrap();
    let doc = read_doc(&path).unwrap();
    let repos = doc["hooks"]["repos"].as_table().unwrap();
    assert_eq!(values(repos.get(&key).unwrap()), vec!["format"]);

    unignore_in(&path, &key, &[Check::Format.into()]).unwrap();
    assert!(read_doc(&path).unwrap().get("hooks").is_none());

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn folder_target_is_the_current_folder_prefix() {
    let key = target(None, TargetKind::Folder).unwrap();
    assert!(key.ends_with("/*"), "{key}");
    assert!(!key.contains('\\'), "{key}");
}

#[test]
fn ignore_accepts_the_tasks_action() {
    assert_eq!(
        parse_checks(&["tasks".to_string()]).unwrap(),
        vec![Builtin::Action(crate::hooks::Action::Tasks)]
    );
}
