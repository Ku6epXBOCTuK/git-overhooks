use super::*;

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
    let plan = build_plan(&root);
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
        vec![Change {
            kind: ChangeKind::Declaration,
            old_span: 0..0,
            replacement: String::new(),
            old_line: 1,
        }],
    );
    let error = stage_accepted(&root, &accepted, &BTreeMap::new()).unwrap_err();
    assert!(
        error.to_string().contains("git ls-files --stage"),
        "{error}"
    );

    let _ = std::fs::remove_dir_all(&root);
}
