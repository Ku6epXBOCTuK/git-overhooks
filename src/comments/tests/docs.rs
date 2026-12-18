use super::*;

fn doc_config() -> CommentConfig {
    CommentConfig {
        doc_paths: vec!["src/components/**".to_string()],
        ..CommentConfig::default()
    }
}

const PROP_DOC: &str = "interface Props {\n  /** Text on the button. */\n  label?: string;\n}\n";

#[test]
fn plain_jsdoc_in_doc_path_is_not_reported() {
    let (output, findings) = process_source(
        PROP_DOC,
        "src/components/Button.svelte",
        &syntax(),
        &doc_config(),
        Mode::Report,
    );
    assert_eq!(output, None);
    assert!(findings.is_empty());
}

#[test]
fn plain_jsdoc_outside_doc_path_is_reported() {
    let (_, findings) = process_source(
        PROP_DOC,
        "src/App.svelte",
        &syntax(),
        &doc_config(),
        Mode::Report,
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::NoKeyword);
}

#[test]
fn doc_comment_is_not_removed_by_remove() {
    let (output, findings) = process_source(
        PROP_DOC,
        "src/components/Button.svelte",
        &syntax(),
        &doc_config(),
        Mode::RewriteRemove,
    );
    assert_eq!(output, None);
    assert!(findings.is_empty());
}

#[test]
fn description_tag_is_documentation() {
    let (output, findings) = run("/** @description Text. */\nlet x = 1;\n");
    assert_eq!(output, None);
    assert!(findings.is_empty());
}

#[test]
fn detached_description_tag_outside_doc_paths_is_reported() {
    let (output, findings) = process_source(
        "/** @description Text. */\n\nlet x = 1;\n",
        "src/App.ts",
        &syntax(),
        &CommentConfig::default(),
        Mode::Report,
    );
    assert_eq!(output, None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::NoKeyword);
    assert_eq!(findings[0].line, 1);
}

#[test]
fn safety_keyword_is_scoped_to_rust() {
    let source = "// SAFETY: pointer is valid\nunsafe {}\n";
    let (output, findings) = run_rust(source, Mode::Report);
    assert_eq!(output, None);
    assert!(findings.is_empty());

    let (_, findings) = run(source);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::NoKeyword);
}

#[test]
fn rust_doc_non_ascii_is_reported_not_rewritten() {
    let source = "/// # Примеры\n/// text\npub fn f() {}\n";
    let (output, findings) = run_rust(source, Mode::Report);
    assert_eq!(output, None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::DocNonAscii);
    assert_eq!(findings[0].line, 1);
}

#[test]
fn rust_doc_is_not_removed() {
    let source = "/// # Examples\n/// text\npub fn f() {}\n";
    let (output, findings) = run_rust(source, Mode::RewriteRemove);
    assert_eq!(output, None);
    assert!(findings.is_empty());
}

#[test]
fn rust_doc_ascii_is_clean() {
    let source = "/// Returns `value`.\n///\n/// # Examples\n///\n/// let x = 1;\npub fn f() {}\n";
    let (output, findings) = run_rust(source, Mode::Report);
    assert_eq!(output, None);
    assert!(findings.is_empty());
}

#[test]
fn plain_rust_doc_is_a_normal_comment() {
    let source = "/// just a note\nfn f() {}\n";
    let (output, findings) = run_rust(source, Mode::Report);
    assert_eq!(output, None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::NoKeyword);

    let (output, _) = run_rust(source, Mode::RewriteRemove);
    assert_eq!(output.as_deref(), Some("fn f() {}\n"));
}

#[test]
fn rust_doc_above_private_item_is_a_normal_comment() {
    let source = "/// # Examples\n/// text\nfn f() {}\n";
    let (output, findings) = run_rust(source, Mode::Report);
    assert_eq!(output, None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::NoKeyword);

    let (output, _) = run_rust(source, Mode::RewriteRemove);
    assert_eq!(output.as_deref(), Some("fn f() {}\n"));
}

#[test]
fn rust_doc_above_private_item_reports_plain_non_ascii() {
    let source = "/// # Примеры\n/// text\nfn f() {}\n";
    let (_, findings) = run_rust(source, Mode::Report);
    assert_eq!(findings.len(), 2);
    assert!(
        findings
            .iter()
            .any(|finding| finding.action == Action::NonAscii)
    );
    assert!(
        findings
            .iter()
            .any(|finding| finding.action == Action::NoKeyword)
    );
}

#[test]
fn detached_rust_doc_is_a_normal_comment() {
    let source = "/// # Examples\n/// text\n\npub fn f() {}\n";
    let (_, findings) = run_rust(source, Mode::Report);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].action, Action::NoKeyword);
}

#[test]
fn jsdoc_linkplain_is_documentation() {
    let source = "/** See {@linkplain Foo}. */\nexport function f() {}\n";
    let (output, findings) = process_source(
        source,
        "src/App.ts",
        &syntax(),
        &CommentConfig::default(),
        Mode::Report,
    );
    assert_eq!(output, None);
    assert!(findings.is_empty());
}
