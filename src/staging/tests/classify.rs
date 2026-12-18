use super::*;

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
fn replacement_is_not_a_deletion() {
    assert_eq!(verdict_text("if a > b {", "if a < b {"), "if a > b {\n");
}

#[test]
fn pure_deletion_is_staged() {
    let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +0,0 @@\n-if a > b {\n";
    let old = "if a > b {\n";
    let pair = SourceAnalysis::parse(old, "", "a.rs", SyntaxFamily::Rust);
    let parsed_group = group(diff);
    let changes = classify_group(&parsed_group, old, "", &pair);
    assert_eq!(stage_changes(old, &changes), "");
}

#[test]
fn argument_replacement_is_staged() {
    assert_eq!(verdict_text("foo(a, b);", "foo(a, c);"), "foo(a, c);\n");
    assert_eq!(verdict_text("&entry(", "&record("), "&record(\n");
}

#[test]
fn field_replacement_is_staged() {
    assert_eq!(
        verdict_text("let x = entity.field1;", "let x = entity.field2.field1;"),
        "let x = entity.field2.field1;\n"
    );
}

#[test]
fn blank_addition_is_staged() {
    let old = "fn a() {}\nfn b() {}\n";
    let new = "fn a() {}\n\nfn b() {}\n";
    let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1,0 +2 @@\n+\n";
    let pair = SourceAnalysis::parse(old, new, "a.rs", SyntaxFamily::Rust);
    let parsed_group = group(diff);
    let changes = classify_group(&parsed_group, old, new, &pair);
    assert_eq!(stage_changes(old, &changes), new);
}

#[test]
fn blank_replacement_in_mixed_group_is_staged() {
    let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n-\n-if a > b {\n+if a < b {\n";
    let old = "\nif a > b {\n";
    let new = "if a < b {\n";
    let pair = SourceAnalysis::parse(old, new, "a.rs", SyntaxFamily::Rust);
    let parsed_group = group(diff);
    let changes = classify_group(&parsed_group, old, new, &pair);
    assert_eq!(stage_changes(old, &changes), "if a > b {\n");
}

#[test]
fn pure_addition_is_skipped() {
    let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -0,0 +1 @@\n+let x = 1;\n";
    let new = "let x = 1;\n";
    let pair = SourceAnalysis::parse("", new, "a.rs", SyntaxFamily::Rust);
    let parsed_group = group(diff);
    let changes = classify_group(&parsed_group, "", new, &pair);
    assert_eq!(stage_changes("", &changes), "");
}

#[test]
fn import_addition_is_staged() {
    let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -0,0 +2 @@\n+    new::{ b ( c ) },\n";
    let source = "use crate::{\n    new::{ b ( c ) },\n    keep,\n};\n";
    let pair = SourceAnalysis::parse("", source, "a.rs", SyntaxFamily::Rust);
    let parsed_group = group(diff);
    let changes = classify_group(&parsed_group, "", source, &pair);
    assert_eq!(stage_changes("", &changes), "    new::{ b ( c ) },\n");
}

#[test]
fn interface_addition_is_staged() {
    let root = repo("interface-addition");
    let base =
        "interface Props {\n    projects: Project[];\n    client?: string;\n}\n\nlet x = 1;\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "interface Props {\n    projects: Project[];\n    client?: string;\n    actor?: string;\n}\n\nlet x = 1;\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    apply_plan(&root);
    assert_eq!(staged(&root, "a.ts"), worktree);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn exported_interface_addition_is_staged() {
    let root = repo("exported-interface-addition");
    let base = "export interface ActivityView {\n\tsource: string;\n}\n\nlet x = 1;\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree =
        "export interface ActivityView {\n\tsource: string;\n\tclient: string;\n}\n\nlet x = 1;\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    apply_plan(&root);
    assert_eq!(staged(&root, "a.ts"), worktree);

    let _ = std::fs::remove_dir_all(&root);
}
