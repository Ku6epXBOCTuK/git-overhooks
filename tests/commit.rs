use std::{fs, path::Path, path::PathBuf, process::Command};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("git output is utf-8")
        .trim()
        .to_string()
}

fn repo(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("goh-commit-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create temp repo");
    git(&root, &["init", "-q"]);
    git(&root, &["config", "user.email", "test@example.com"]);
    git(&root, &["config", "user.name", "Test User"]);

    let hooks = root.join("hooks");
    fs::create_dir(&hooks).expect("create hooks dir");
    let hook = hooks.join("pre-commit");
    fs::write(&hook, "#!/bin/sh\nprintf ok > hook-ran.txt\n").expect("write hook");
    #[cfg(unix)]
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("make hook executable");
    git(
        &root,
        &["config", "core.hooksPath", &hooks.to_string_lossy()],
    );
    root
}

fn stage(root: &Path, name: &str) {
    fs::write(root.join(name), name).expect("write file");
    git(root, &["add", name]);
}

fn commit(root: &Path, args: &[&str]) {
    let output = Command::new(env!("CARGO_BIN_EXE_goh"))
        .args(args)
        .current_dir(root)
        .output()
        .expect("run goh");
    assert!(
        output.status.success(),
        "goh {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn commit_uses_conventional_subject() {
    let root = repo("subject");

    stage(&root, "first.txt");
    commit(&root, &["commit", "docs", "meant"]);
    assert_eq!(git(&root, &["log", "-1", "--pretty=%s"]), "docs: meant");
    assert!(
        root.join("hook-ran.txt").exists(),
        "pre-commit hook did not run"
    );

    stage(&root, "second.txt");
    commit(&root, &["commit", "fix", "bug", "parser"]);
    assert_eq!(
        git(&root, &["log", "-1", "--pretty=%s"]),
        "fix(parser): bug"
    );

    fs::remove_dir_all(&root).expect("remove temp repo");
}

#[test]
fn commit_amends_previous_commit() {
    let root = repo("amend");

    stage(&root, "first.txt");
    commit(&root, &["commit", "docs", "meant"]);
    assert_eq!(git(&root, &["rev-list", "--count", "HEAD"]), "1");

    stage(&root, "second.txt");
    commit(&root, &["commit", "fix", "bug", "--amend", "--no-edit"]);
    assert_eq!(git(&root, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(git(&root, &["log", "-1", "--pretty=%s"]), "fix: bug");

    fs::remove_dir_all(&root).expect("remove temp repo");
}
