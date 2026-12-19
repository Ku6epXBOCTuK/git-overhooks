use super::*;
use goh_core::file_set;

#[test]
fn rewrite_preserves_crlf_line_endings() {
    let source = "// to-do: x\r\nlet y = 2;\r\n";
    let (output, _) = run(source);
    assert_eq!(output.as_deref(), Some("// TODO: x\r\nlet y = 2;\r\n"));

    let source = "// drop\r\nlet a = 1;\r\n";
    let (output, _) = run_with_remove(source);
    assert_eq!(output.as_deref(), Some("let a = 1;\r\n"));
}

#[test]
fn write_mode_rewrites_worktree_files() {
    let root = std::env::temp_dir().join(format!("goh-comments-write-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("a.rs");
    std::fs::write(&file, "// NOTE: one\n// two\n// three\n// four\n").unwrap();

    let selection = selection(&root, "a.rs", goh_core::git_util::SourceOrigin::Worktree);
    let file_set::Selection::Worktree(files) = &selection else {
        panic!("write test needs a worktree selection");
    };
    let report = comments::rewrite(
        &root,
        files,
        comments::Remove::Keep,
        &crate::test_app("comments"),
    )
    .unwrap();
    assert_eq!(report.rewritten_files, 1);
    assert_eq!(report.findings.len(), 1);
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.contains("// NOTE: [cut] one"), "{written}");

    let _ = std::fs::remove_dir_all(&root);
}
