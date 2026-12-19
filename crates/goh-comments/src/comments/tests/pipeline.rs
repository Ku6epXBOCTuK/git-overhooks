use super::*;

#[test]
fn broken_encoding_is_reported_and_fails() {
    let root = std::env::temp_dir().join(format!("goh-comments-broken-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("broken.rs"), b"// \xe2\xe2\xe2\n").unwrap();

    let report = comments::check(
        &root,
        &selection(
            &root,
            "broken.rs",
            goh_core::git_util::SourceOrigin::Worktree,
        ),
        comments::Remove::Keep,
        &crate::test_app("comments"),
    )
    .unwrap();
    assert_eq!(report.broken_encoding, vec!["broken.rs".to_string()]);
    assert!(report.failed());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn string_content_is_not_treated_as_a_comment() {
    let source = "let a = r#\"\n    // text\n\"#;\n// drop me\n";
    let rust = Syntax {
        language: goh_core::Language::Rust,
        strings: lexer::StringStyle::Raw,
        ..syntax()
    };
    let (output, findings) = process_source(
        source,
        "a.rs",
        &rust,
        &CommentConfig::default(),
        Mode::RewriteRemove,
    );
    assert_eq!(output.as_deref(), Some("let a = r#\"\n    // text\n\"#;\n"));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, 4);
}

#[test]
fn removes_and_keeps_surrounding_code() {
    let source = "let a = 1;\n// drop me\nlet z = 0;\n// NOTE: keep\nlet b = 2;\n";
    let (output, findings) = run_with_remove(source);
    assert_eq!(
        output.as_deref(),
        Some("let a = 1;\nlet z = 0;\n// NOTE: keep\nlet b = 2;\n")
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, 2);
}

#[test]
fn comment_without_keyword_is_kept_without_remove() {
    let source = "let a = 1;\n// drop me\nlet z = 0;\n";
    let (output, findings) = run(source);
    assert_eq!(output, None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::NoKeyword);
}

#[test]
fn multiple_blocks_keep_line_numbers() {
    let source = "// drop\nlet a = 1;\n// drop\nlet b = 2;\n// NOTE: keep2\n";
    let (output, findings) = run_with_remove(source);
    assert_eq!(
        output.as_deref(),
        Some("let a = 1;\nlet b = 2;\n// NOTE: keep2\n")
    );
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0].line, 1);
    assert_eq!(findings[1].line, 3);
}

#[test]
fn trailing_comment_survives_kept() {
    let source = "let x = 1; // NOTE: keep\n";
    let (output, findings) = run(source);
    assert_eq!(output, None);
    assert!(findings.is_empty());
}

#[test]
fn trailing_comment_removed_keeps_code() {
    let source = "let x = 1; // remove this\nlet y = 2;\n";
    let (output, _) = run_with_remove(source);
    assert_eq!(output.as_deref(), Some("let x = 1;\nlet y = 2;\n"));
}

#[test]
fn non_ascii_is_reported_not_rewritten() {
    let source = "// NOTE: русский текст\n";
    let (output, findings) = run(source);
    assert_eq!(output, None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::NonAscii);
}

#[test]
fn non_ascii_message_omits_keyword_when_absent() {
    let finding = |keyword| Finding {
        file: "a.rs".to_string(),
        line: 1,
        action: Action::NonAscii,
        keyword,
        original: None,
    };
    assert_eq!(
        describe(&finding(Some("NOTE".to_string())), "NOTE:", Mode::Report),
        "non-ascii characters in comment (keyword NOTE)"
    );
    assert_eq!(
        describe(&finding(None), "NOTE:", Mode::Report),
        "non-ascii characters in comment"
    );
}

#[test]
fn doc_comment_does_not_swallow_file() {
    let source = "/// doc\npub fn b() {}\n\n// NOTE: one\n// two\n// three\n// four\n";
    let (output, findings) = run(source);
    assert_eq!(
        output.as_deref(),
        Some("/// doc\npub fn b() {}\n\n// NOTE: [cut] one\n// two\n// three\n")
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::Truncated { lines: 4, max: 3 });
    assert_eq!(findings[0].line, 4);
}

#[test]
fn clean_file_untouched() {
    let source = "fn main() {}\n";
    let (output, findings) = run(source);
    assert_eq!(output, None);
    assert!(findings.is_empty());
}

#[test]
fn one_block_reports_every_problem() {
    let source = "// plain text\n// second\n// third\n// fourth\n";
    let (output, findings) = run(source);
    assert_eq!(
        output.as_deref(),
        Some("// plain [cut] text\n// second\n// third\n")
    );
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0].action, Action::NoKeyword);
    assert_eq!(findings[1].action, Action::Truncated { lines: 4, max: 3 });
    assert_eq!(findings[0].line, 1);
    assert_eq!(findings[1].line, 1);
}

#[test]
fn removed_block_reports_only_the_removal() {
    let source = "// plain text\n// second\n// third\n// fourth\n";
    let (output, findings) = run_with_remove(source);
    assert!(output.is_some());
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::NoKeyword);
}

#[test]
fn normalized_keyword_is_named_in_report() {
    let source = "/** to-do: fix */\nlet x = 1;\n";
    let (output, findings) = run(source);
    assert_eq!(output.as_deref(), Some("/** TODO: fix */\nlet x = 1;\n"));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].keyword.as_deref(), Some("TODO"));
    assert_eq!(findings[0].original.as_deref(), Some("to-do"));
}

#[test]
fn no_trailing_newline_preserved() {
    let source = "// drop\nlet x = 1;";
    let (output, _) = run_with_remove(source);
    assert_eq!(output.as_deref(), Some("let x = 1;"));
}

// NOTE: staged-mode tests talk to the git index, so a temporary repo is
// created and cleaned up inside the test.
