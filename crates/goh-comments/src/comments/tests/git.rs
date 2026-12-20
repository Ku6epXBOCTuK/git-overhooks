use super::*;

#[test]
fn reads_staged_content_not_worktree() {
    use std::process::Command;

    let app_dir = std::env::temp_dir().join(format!("goh-test-app-{}", std::process::id()));
    let root = std::env::temp_dir().join(format!("goh-staged-{}", std::process::id()));

    if root.exists() {
        let _ = std::fs::remove_dir_all(&root);
    }

    if app_dir.exists() {
        let _ = std::fs::remove_dir_all(&app_dir);
    }

    std::fs::create_dir_all(&root).unwrap();
    let app = goh_core::AppPaths::new(app_dir);

    Command::new("git")
        .args(["init", "-q", &root.to_string_lossy()])
        .status()
        .unwrap();
    Command::new("git")
        .args(["config", "user.email", "test@example.com"])
        .current_dir(&root)
        .status()
        .unwrap();
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(&root)
        .status()
        .unwrap();

    let file = root.join("foo.rs");
    // NOTE: Worktree: NOTE (will be overridden by the staged content).
    std::fs::write(&file, "// NOTE: keep\nfn main() {}\n").unwrap();

    // NOTE: Stage a comment without a keyword; then change the worktree without
    // staging, so the worktree only has a NOTE.
    std::fs::write(&file, "// just a comment\nfn main() {}\n").unwrap();
    Command::new("git")
        .args(["add", "foo.rs"])
        .current_dir(&root)
        .status()
        .unwrap();
    std::fs::write(&file, "// NOTE: keep\nfn main() {}\n").unwrap();

    // NOTE: Worktree now has a NOTE (unstaged), index has a comment without a keyword (staged).
    let staged =
        goh_core::git_util::read_staged_bytes(&root, "foo.rs").expect("read staged content");
    let staged = String::from_utf8(staged).expect("staged content is valid UTF-8");
    assert!(staged.contains("// just a comment"));
    assert!(!staged.contains("// NOTE: keep"));

    // NOTE: run() with Mode::Report must report the staged comment, not the
    // worktree NOTE. The NOTE comment is not even listed, and the staged
    // "just a comment" would be reported as removed.
    let report = comments::check(
        &root,
        &selection(&root, "foo.rs", goh_core::git_util::SourceOrigin::Index),
        comments::Remove::Keep,
        &app,
    )
    .unwrap();
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].action, Action::NoKeyword);
    assert!(report.findings[0].keyword.is_none());
}
