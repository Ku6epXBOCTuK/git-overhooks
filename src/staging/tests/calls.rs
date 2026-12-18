use super::*;

#[test]
fn apply_stages_deleted_call_argument_in_place() {
    let root = repo("call-argument");
    let base = "fn main() {\n    record_request(\n        &db,\n        &entry(\n            \"attachments_add\",\n            json!({\"title\": \"visible\"}),\n        ),\n        at(4, 1),\n    )\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let expected = "fn main() {\n    record_request(\n        &db,\n        &record(\n            \"attachments_add\",\n            json!({\"title\": \"visible\"}),\n        ),\n    )\n}\n";
    std::fs::write(root.join("a.rs"), expected).unwrap();

    apply_plan(&root);
    assert_eq!(staged(&root, "a.rs"), expected);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn expanded_call_with_added_argument_is_staged() {
    let root = repo("expanded-call");
    let base = "async fn run() {\n    let outcome = restore_snapshot_offline(&source, &db_path, &dir.join(\"backups\"), at(4))\n        .await\n        .unwrap();\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "async fn run() {\n    let outcome = restore_snapshot_offline(\n        &source,\n        &db_path,\n        &dir.join(\"backups\"),\n        at(4),\n        &crate::test_support::admin_grant(),\n    )\n        .await\n        .unwrap();\n    let tail = 2;\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "async fn run() {\n    let outcome = restore_snapshot_offline(\n        &source,\n        &db_path,\n        &dir.join(\"backups\"),\n        at(4),\n        &crate::test_support::admin_grant(),\n    )\n        .await\n        .unwrap();\n    let tail = 1;\n}\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn expanded_call_inside_assert_macro_is_staged() {
    let root = repo("macro-expanded-call");
    let base = "async fn run() {\n    assert!(\n        search_request_log(&db, &RequestLogFilter::default(), limit, offset)\n            .await\n            .is_err()\n    );\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "async fn run() {\n    assert!(\n        search_request_log(\n            &db,\n            &crate::test_support::admin_grant(),\n            &RequestLogFilter::default(),\n            limit,\n            offset\n        )\n        .await\n        .is_err()\n    );\n    let tail = 2;\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "async fn run() {\n    assert!(\n        search_request_log(\n            &db,\n            &crate::test_support::admin_grant(),\n            &RequestLogFilter::default(),\n            limit,\n            offset\n        )\n        .await\n        .is_err()\n    );\n    let tail = 1;\n}\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn logic_change_inside_assert_macro_is_not_staged() {
    let root = repo("macro-logic-change");
    let base = "async fn run() {\n    assert!(\n        !check(&db)\n            .await\n    );\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "async fn run() {\n    assert!(\n        check(&db)\n            .await\n    );\n    let tail = 2;\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn multiline_macro_body_change_is_not_staged() {
    let root = repo("multiline-macro");
    let base = "fn run() {\n    log!(\n        first,\n    );\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree =
        "fn run() {\n    log!(\n        first,\n        second,\n    );\n    let tail = 2;\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn reindented_call_chain_with_added_argument_is_staged() {
    let root = repo("reindented-call-chain");
    let base = "async fn run() {\n    let outcome = restore_snapshot_offline(&source, &db_path, &dir.join(\"backups\"), at(4))\n            .await\n            .unwrap();\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "async fn run() {\n    let outcome = restore_snapshot_offline(\n            &source,\n            &db_path,\n            &dir.join(\"backups\"),\n            at(4),\n            &crate::test_support::admin_grant(),\n        )\n        .await\n        .unwrap();\n    let tail = 2;\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "async fn run() {\n    let outcome = restore_snapshot_offline(\n            &source,\n            &db_path,\n            &dir.join(\"backups\"),\n            at(4),\n            &crate::test_support::admin_grant(),\n        )\n        .await\n        .unwrap();\n    let tail = 1;\n}\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn inserted_multiline_call_argument_is_staged() {
    let root = repo("inserted-call-argument");
    let base = "fn run() {\n    restore_snapshot_offline(\n        &source,\n        &db_path,\n        at(4),\n    );\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {\n    restore_snapshot_offline(\n        &source,\n        &db_path,\n        at(4),\n        &crate::test_support::admin_grant(),\n    );\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn inserted_call_argument_with_array_literal_is_staged() {
    let root = repo("inserted-array-argument");
    let base = "fn run() {\n    create_document(\n        &db,\n        \"Guide\",\n    );\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {\n    create_document(\n        &db,\n        &caller(&[\"log\"]),\n        \"Guide\",\n    );\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_multiline_call_is_not_staged() {
    let root = repo("new-multiline-call");
    let base = "fn run() {\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {\n    restore_snapshot_offline(\n        &source,\n        &db_path,\n        at(4),\n    );\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn mixed_group_leaves_replacement_and_deletion_unstaged() {
    let root = repo("mixed-group");
    let base = "fn main() {\n    if a > b {\n        let x = 1;\n    }\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn main() {\n    if a < b {\n    }\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    apply_plan(&root);

    let index = staged(&root, "a.rs");
    assert_eq!(index, base);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn collapsed_call_argument_is_staged() {
    let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -2,3 +2 @@\n-    let mut query = QueryBuilder::<Sqlite>::new(\n-        \"SELECT created_at FROM activity\",\n-    );\n+    let mut query = QueryBuilder::<Sqlite>::new(activity_columns());\n";
    let old = "fn build() {\n    let mut query = QueryBuilder::<Sqlite>::new(\n        \"SELECT created_at FROM activity\",\n    );\n}\n";
    let new =
        "fn build() {\n    let mut query = QueryBuilder::<Sqlite>::new(activity_columns());\n}\n";
    let pair = SourceAnalysis::parse(old, new, "a.rs", SyntaxFamily::Rust);
    let parsed_group = group(diff);
    let changes = classify_group(&parsed_group, old, new, &pair);
    assert_eq!(stage_changes(old, &changes), new);
}

#[test]
fn apply_stages_collapsed_call_argument() {
    let root = repo("collapsed-call");
    let base = "fn build() {\n    let mut query = QueryBuilder::<Sqlite>::new(\n        \"SELECT created_at, source, client, op, entity FROM activity WHERE 1 = 1\",\n    );\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree =
        "fn build() {\n    let mut query = QueryBuilder::<Sqlite>::new(activity_columns());\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    apply_plan(&root);
    assert_eq!(staged(&root, "a.rs"), worktree);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rejected_replacement_keeps_the_old_line() {
    let root = repo("rejected-replacement");
    let base = "fn main() {\n    if a > b {\n        let x = 1;\n    }\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn main() {\n    if a < b {\n        let x = 2;\n    }\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    let plan = build_plan(&root);
    assert_eq!(plan.summary().accepted, 0);
    plan.apply().unwrap();
    assert_eq!(staged(&root, "a.rs"), base);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn groups_keep_carriage_returns() {
    let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\r\n+new\r\n";
    let parsed = group(diff);
    assert_eq!(parsed.removed, ["old\r"]);
    assert_eq!(parsed.added, ["new\r"]);
}

#[test]
fn signature_parameter_and_body_argument_are_staged_together() {
    let root = repo("signature-parameter");
    let base = "pub async fn read_attachment_file(\n    db: &Db,\n    media_dir: &Path,\n    id: &AttachmentId,\n) -> Result<AttachmentContents> {\n    if a > b {\n        read_stored(db, media_dir, id, false).await\n    }\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "pub async fn read_attachment_file(\n    db: &Db,\n    media_dir: &Path,\n    id: &AttachmentId,\n    scope: &ReadScope,\n) -> Result<AttachmentContents> {\n    if a < b {\n        read_stored(db, media_dir, id, false, scope).await\n    }\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "pub async fn read_attachment_file(\n    db: &Db,\n    media_dir: &Path,\n    id: &AttachmentId,\n    scope: &ReadScope,\n) -> Result<AttachmentContents> {\n    if a > b {\n        read_stored(db, media_dir, id, false, scope).await\n    }\n}\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn single_line_signature_change_is_staged_and_body_change_is_not() {
    let root = repo("single-line-signature");
    let base = "fn compute(a: u32) -> u32 { a + 1 }\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn compute(a: u32, b: u32) -> u32 { a + 1 }\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    assert_eq!(stage_all(&root), worktree);

    let mixed = "fn compute(a: u32, b: u32) -> u32 { a + 2 }\n";
    std::fs::write(root.join("a.rs"), mixed).unwrap();
    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_function_after_trait_method_is_not_staged() {
    let root = repo("new-function-after-trait");
    let base = "trait T {\n    fn old();\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "trait T {\n    fn old();\n    fn new(\n        a: u32,\n    ) {\n        todo!();\n    }\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn arrow_parameter_addition_is_staged() {
    let root = repo("arrow-parameter");
    let base = "const read = (\n    client: string,\n) => client;\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "const read = (\n    client: string,\n    role: string,\n) => client;\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.ts"), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn multiline_declaration_reformat_with_argument_change_is_fully_staged() {
    let root = repo("multiline-declaration-reformat");
    let base = "fn main() {\n    let config =\n        Config::from_lookup(|name| (name == \"XBOCT_LOG_DB\").then(|| \":memory:\".to_string()))\n            .expect(\"config\");\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn main() {\n    let config = Config::from_lookup(DataDir::new(\".\").unwrap(), |_| None).expect(\"config\");\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    apply_plan(&root);
    assert_eq!(staged(&root, "a.rs"), worktree);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn typescript_multiline_declaration_reformat_is_fully_staged() {
    let root = repo("ts-multiline-declaration-reformat");
    let base = "export function run() {\n\tconst config =\n\t\tfromLookup(\"a\", \"b\")\n\t\t\t.expect(\"config\");\n}\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "export function run() {\n\tconst config = fromLookup(\"c\", \"d\").expect(\"config\");\n}\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    apply_plan(&root);
    assert_eq!(staged(&root, "a.ts"), worktree);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn accepted_reformat_is_staged_next_to_rejected_logic_in_same_hunk() {
    let root = repo("mixed-hunk-reformat");
    let base = "fn run() {\n    let x =\n        foo(a)\n            .bar();\n    if a > b {\n        keep();\n    }\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree =
        "fn run() {\n    let x = foo(b).bar();\n    if a < b {\n        keep();\n    }\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected =
        "fn run() {\n    let x = foo(b).bar();\n    if a > b {\n        keep();\n    }\n}\n";

    apply_plan(&root);
    assert_eq!(staged(&root, "a.rs"), expected);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn changed_comment_inside_reformatted_declaration_is_not_staged() {
    let root = repo("reformatted-comment");
    let base = "fn run() {\n    let x =\n        // NOTE: old note\n        foo(a)\n            .bar();\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {\n    let x = // NOTE: new note\n        foo(b).bar();\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "fn run() {\n    let x =\n        // NOTE: old note\n        foo(b)\n            .bar();\n}\n";

    apply_plan(&root);
    assert_eq!(staged(&root, "a.rs"), expected);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn blank_line_inside_reformatted_declaration_is_not_staged() {
    let root = repo("reformatted-blank-line");
    let base = "fn run() {\n    let x =\n        foo(a)\n            .bar();\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {\n    let x =\n\n        foo(b)\n            .bar();\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "fn run() {\n    let x =\n        foo(b)\n            .bar();\n}\n";

    apply_plan(&root);
    assert_eq!(staged(&root, "a.rs"), expected);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn deleted_import_before_kept_import_is_staged_without_duplicate() {
    let root = repo("deleted-import-before-kept");
    let base = "use std::collections::BTreeMap;\nuse std::ops::Range;\nuse std::path::Path;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "use std::collections::BTreeMap;\nuse std::path::Path;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    apply_plan(&root);
    assert_eq!(staged(&root, "a.rs"), worktree);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_arrow_function_is_not_staged() {
    let root = repo("new-arrow");
    let base = "const keep = 1;\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "const keep = 1;\nconst read = (\n    client: string,\n) => client;\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.ts"), base);
    let _ = std::fs::remove_dir_all(&root);
}
