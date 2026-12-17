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

fn stage_all(root: &Path) -> String {
    apply_plan(root);
    staged(root, "a.rs")
}

fn staged_after_plan(root: &Path, path: &str) -> String {
    apply_plan(root);
    staged(root, path)
}

#[test]
fn struct_definition_addition_is_staged() {
    let root = repo("struct-addition");
    let base = "let tail = 1;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "#[derive(Serialize, JsonSchema)]\n#[serde(rename_all = \"camelCase\")]\npub struct Health {\n    pub ok: bool,\n    pub app: &'static str,\n}\n\nlet tail = 1;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn struct_directives_and_fields_are_staged_and_other_changes_skipped() {
    let root = repo("struct-changes");
    let base = "#[derive(Serialize)]\n#[serde(rename_all = \"snake_case\")]\npub struct Health {\n    pub ok: bool,\n    pub app: &'static str,\n}\n\nlet tail = 1;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "#[derive(Serialize, JsonSchema)]\n#[serde(rename_all = \"camelCase\")]\npub struct Health {\n    pub ok: bool,\n    pub version: &'static str,\n    pub instance_id: String,\n}\n\nlet tail = 2;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "#[derive(Serialize, JsonSchema)]\n#[serde(rename_all = \"camelCase\")]\npub struct Health {\n    pub ok: bool,\n    pub version: &'static str,\n    pub instance_id: String,\n}\n\nlet tail = 1;\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn enum_definition_addition_is_staged() {
    let root = repo("enum-addition");
    let base = "let tail = 1;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "#[derive(Debug, Clone, PartialEq, Eq)]\npub enum UserAction {\n    List,\n    Add {\n        username: String,\n        admin: bool,\n    },\n    Reset {\n        username: String,\n    },\n    Grant {\n        username: String,\n        project_id: String,\n        role: String,\n    },\n    Revoke {\n        username: String,\n        project_id: String,\n    },\n    SetRole {\n        username: String,\n        admin: bool,\n    },\n}\n\nlet tail = 1;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn enum_variant_changes_are_staged_and_other_changes_skipped() {
    let root = repo("enum-changes");
    let base = "#[derive(Debug, Clone, PartialEq, Eq)]\npub enum UserAction {\n    List,\n    Add { username: String },\n    Reset { username: String },\n}\n\nlet tail = 1;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "#[derive(Debug, Clone, PartialEq, Eq)]\npub enum UserAction {\n    List,\n    Add {\n        username: String,\n        admin: bool,\n    },\n    Reset {\n        username: String,\n    },\n}\n\nlet tail = 2;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "#[derive(Debug, Clone, PartialEq, Eq)]\npub enum UserAction {\n    List,\n    Add {\n        username: String,\n        admin: bool,\n    },\n    Reset {\n        username: String,\n    },\n}\n\nlet tail = 1;\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn multiline_import_replacement_at_end_is_fully_staged() {
    let root = repo("multiline-import-eof");
    let base = "pub mod validation;\n\npub use framework::*;\npub use registry::{DOCUMENTED_NAMES, dispatch, metadata, operation_schema, tool_schema};\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "pub mod validation;\n\npub use framework::*;\npub use registry::{\n    DOCUMENTED_NAMES, OperationSchema, dispatch, metadata, operation_schema, tool_schema,\n};\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn multiline_import_replacement_in_middle_keeps_following_lines() {
    let root = repo("multiline-import-middle");
    let base = "use a::{X};\nlet x = 1;\nfn tail() {}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "use a::{\n    X,\n    Y,\n};\nlet x = 1;\nfn tail() {}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn collapsed_import_replacement_is_fully_staged() {
    let root = repo("collapsed-import");
    let base = "use a::{\n    X,\n    Y,\n};\nlet x = 1;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "use a::{X, Y};\nlet x = 1;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn destructuring_addition_is_staged() {
    let root = repo("destructuring-addition");
    let base = "let {\n    projects,\n    activeProject,\n}: Props = $props();\n\nlet x = 1;\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "let {\n    projects,\n    activeProject,\n    actor = $bindable(\"\"),\n}: Props = $props();\n\nlet x = 1;\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    apply_plan(&root);
    assert_eq!(staged(&root, "a.ts"), worktree);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_let_else_access_check_stays_unstaged_while_signature_change_is_staged() {
    let root = repo("new-let-else");
    let base = "async fn delete_attachment(mut sql: impl Sql, id: &AttachmentId) -> Result<Attachment> {\n    let mut conn = sql.conn().await?;\n    let row = row_by_id(&mut *conn, id).await?;\n    Ok(row)\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "async fn delete_attachment(\n    mut sql: impl Sql,\n    caller: &crate::Caller,\n    id: &AttachmentId,\n) -> Result<Attachment> {\n    let mut conn = sql.conn().await?;\n    let Some(project) = crate::access::resolve::project_of_attachment(&mut conn, id).await? else {\n        return Err(DomainError::AttachmentNotFound(id.to_string()).into());\n    };\n    let _write = caller.write(&project)?;\n    let row = row_by_id(&mut *conn, id).await?;\n    Ok(row)\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "async fn delete_attachment(\n    mut sql: impl Sql,\n    caller: &crate::Caller,\n    id: &AttachmentId,\n) -> Result<Attachment> {\n    let mut conn = sql.conn().await?;\n    let row = row_by_id(&mut *conn, id).await?;\n    Ok(row)\n}\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn private_function_signature_does_not_cover_preceding_code() {
    let root = repo("private-signature-span");
    let base =
        "async fn first() {\n    let tail = 1;\n}\n\nasync fn second() {\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "async fn first() {\n    let Some(project) = resolve().await else {\n        return Err(Error::NotFound);\n    };\n    let _write = caller.write(&project)?;\n    let tail = 1;\n}\n\nasync fn second() {\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn private_function_signature_change_is_staged_without_body_logic() {
    let root = repo("private-signature-change");
    let base = "async fn first() {\n    let tail = 1;\n}\n\nasync fn second(mut sql: impl Sql) -> Result<()> {\n    let mut conn = sql.conn().await?;\n    let tail = 1;\n    Ok(())\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "async fn first() {\n    let tail = 2;\n}\n\nasync fn second(\n    mut sql: impl Sql,\n    caller: &crate::Caller,\n) -> Result<()> {\n    let mut conn = sql.conn().await?;\n    let Some(project) = resolve().await else {\n        return Err(Error::NotFound);\n    };\n    let tail = 1;\n    Ok(())\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "async fn first() {\n    let tail = 1;\n}\n\nasync fn second(\n    mut sql: impl Sql,\n    caller: &crate::Caller,\n) -> Result<()> {\n    let mut conn = sql.conn().await?;\n    let tail = 1;\n    Ok(())\n}\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn existing_rust_destructuring_binding_change_is_staged() {
    let root = repo("rust-destructuring-binding");
    let base = "fn run() {\n    let (first, second) = pair();\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {\n    let (first, second, third) = pair();\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_multiline_rust_destructuring_statement_is_not_partially_staged() {
    let root = repo("new-rust-destructuring");
    let base = "fn run() {\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {\n    let Some(project) = resolve().await else {\n        return Err(Error::NotFound);\n    };\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn ts_destructuring_logic_change_is_not_staged_and_binding_change_is_staged() {
    let root = repo("ts-destructuring");
    let base = "export function run() {\n\tconst { client } = props;\n\treturn client;\n}\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let stage = |worktree: &str| {
        std::fs::write(root.join("a.ts"), worktree).unwrap();
        apply_plan(&root);
        staged(&root, "a.ts")
    };
    let new_declaration = "export function run() {\n\tconst { client } = props;\n\tconst { actor } = build();\n\treturn client;\n}\n";
    assert_eq!(stage(new_declaration), base);

    let new_initializer =
        "export function run() {\n\tconst { client } = other();\n\treturn client;\n}\n";
    assert_eq!(stage(new_initializer), base);

    let new_binding =
        "export function run() {\n\tconst { client, actor } = props;\n\treturn client;\n}\n";
    assert_eq!(stage(new_binding), new_binding);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn type_and_parameter_additions_are_staged() {
    let root = repo("type-parameter");
    let base =
        "type Props = {\n    client: string;\n};\n\nconst f = ({ client }: Props) => client;\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "type Props = {\n    client: string;\n    actor: string;\n};\n\nconst f = ({ client, actor }: Props) => client;\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    apply_plan(&root);
    assert_eq!(staged(&root, "a.ts"), worktree);

    let _ = std::fs::remove_dir_all(&root);
}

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
fn ast_stages_field_replacement_and_skips_logic_changes() {
    let root = repo("ast-field");
    let base = "fn run(entity: &Entity) {\n    let value = entity.field1;\n    if a > b {\n        use_value(value);\n    }\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run(entity: &Entity) {\n    let value = entity.field2.field1;\n    if a < b {\n        use_value(value);\n    }\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "fn run(entity: &Entity) {\n    let value = entity.field2.field1;\n    if a > b {\n        use_value(value);\n    }\n}\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn ast_skips_macro_body_and_statement_changes() {
    let root = repo("ast-macro");
    let base = "fn run() {\n    log!(first);\n    let tail = 1;\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {\n    log!(first, second);\n    let tail = 2;\n    extra();\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn ast_skips_deleted_statement() {
    let root = repo("ast-delete-logic");
    let base = "fn run() {\n    first();\n    second();\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {\n    first();\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn ast_script_stages_declarations_arguments_arrays_and_skips_conditions() {
    let root = repo("ast-ts");
    let base = "interface Props {\n\tclient: string;\n}\n\nexport function run(db: Db) {\n\tconst items = [1, 2];\n\tif (a > b) {\n\t\tload(db, items);\n\t}\n}\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "import { helper } from \"./helper\";\n\ninterface Props {\n\tclient: string;\n\tactor: string;\n}\n\nexport function run(db: Db) {\n\tconst items = [1, 2, 3];\n\tif (a < b) {\n\t\tload(\n\t\t\tdb,\n\t\t\titems,\n\t\t\thelper(),\n\t\t);\n\t}\n}\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();
    let expected = "import { helper } from \"./helper\";\n\ninterface Props {\n\tclient: string;\n\tactor: string;\n}\n\nexport function run(db: Db) {\n\tconst items = [1, 2, 3];\n\tif (a > b) {\n\t\tload(\n\t\t\tdb,\n\t\t\titems,\n\t\t\thelper(),\n\t\t);\n\t}\n}\n";

    apply_plan(&root);
    assert_eq!(staged(&root, "a.ts"), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn ast_jsx_stages_attribute_addition() {
    let root = repo("ast-tsx");
    let base = "export function View({ title }: Props) {\n\treturn <button title={title}>run</button>;\n}\n";
    std::fs::write(root.join("a.tsx"), base).unwrap();
    git(&root, &["add", "a.tsx"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "export function View({ title }: Props) {\n\treturn <button title={title} disabled>run</button>;\n}\n";
    std::fs::write(root.join("a.tsx"), worktree).unwrap();
    apply_plan(&root);
    assert_eq!(staged(&root, "a.tsx"), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn ast_ts_arrow_and_destructuring_changes_are_staged() {
    let root = repo("ast-ts-arrow");
    let base =
        "type Props = {\n\tclient: string;\n};\n\nconst read = ({ client }: Props) => client;\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "type Props = {\n\tclient: string;\n\tactor: string;\n};\n\nconst read = ({ client, actor }: Props) => client;\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();
    apply_plan(&root);
    assert_eq!(staged(&root, "a.ts"), worktree);
    let _ = std::fs::remove_dir_all(&root);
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

#[test]
fn rust_fallback_stages_declarations_and_signatures() {
    let root = repo("rust-fallback");
    let base = "let broken = 1;\npub struct Health {\n    pub ok: bool,\n}\npub async fn load(\n    id: u32,\n) -> u32 {\n    id\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "let broken = 1;\npub struct Health {\n    pub ok: bool,\n    pub app: String,\n}\npub async fn load(\n    id: u32,\n    name: &str,\n) -> u32 {\n    id\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.rs"), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn script_fallback_stages_declarations_and_signatures() {
    let root = repo("script-fallback");
    let base = "const broken = ;\nexport interface Props {\n    client: string;\n}\n\nconst read = (\n    client: string,\n) => client;\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "const broken = ;\nexport interface Props {\n    client: string;\n    actor: string;\n}\n\nconst read = (\n    client: string,\n    role: string,\n) => client;\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.ts"), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_fallback_ignores_script_declarations_and_arrows() {
    let root = repo("rust-fallback-no-script");
    let base = "let broken = 1;\ninterface Props {\n    client: string;\n}\nconst read = (\n    client: string,\n) => client;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "let broken = 1;\ninterface Props {\n    client: string;\n    actor?: string;\n}\nconst read = (\n    client: string,\n    role: string,\n) => client;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.rs"), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn script_fallback_ignores_rust_declarations() {
    let root = repo("script-fallback-no-rust");
    let base = "const broken = ;\npub struct Health {\n    pub ok: bool,\n}\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree =
        "const broken = ;\npub struct Health {\n    pub ok: bool,\n    pub app: String,\n}\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.ts"), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn script_fallback_arrow_signature_handles_non_ascii_name() {
    let root = repo("script-arrow-non-ascii");
    let base = "const broken = ;\nconst переменная = (\n    cb = () => 1,\n) => cb();\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "const broken = ;\nconst переменная = (\n    cb = () => 1,\n    extra: number,\n) => cb();\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.ts"), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_test_function_with_attribute_and_blank_lines_is_not_staged() {
    let root = repo("new-test-function");
    let base = "fn run() {}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn old() {\n        assert!(run() == ());\n    }\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() {}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn old() {\n        assert!(run() == ());\n    }\n\n    #[test]\n    fn added() {\n        assert_eq!(1, 1);\n    }\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_attribute_on_existing_function_is_staged() {
    let root = repo("existing-function-attribute");
    let base = "fn run() {}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "#[inline]\nfn run() {}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_declaration_with_attributes_and_inner_blank_line_is_staged() {
    let root = repo("declaration-with-blank");
    let base = "fn tail() {}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "#[derive(Debug)]\nstruct Health {\n    ok: bool,\n\n    app: &'static str,\n}\n\nfn tail() {}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn new_decorated_class_is_not_staged() {
    let root = repo("new-decorated-class");
    let base = "export function keep() {\n\treturn 1;\n}\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "export function keep() {\n\treturn 1;\n}\n\n@sealed\nclass Added {}\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.ts"), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_rename_in_match_arm_is_staged() {
    let root = repo("rename-match-arm");
    let base = "fn choose(group: &Group, old: &str, new: &str) -> Decision {\n    match group.rules {\n        LineRules::Rust | LineRules::Script | LineRules::Markup => {\n            decide_heuristics(group, old, new)\n        }\n    }\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn choose(group: &Group, old: &str, new: &str) -> Decision {\n    match group.rules {\n        SourceRules::Rust | SourceRules::Script | SourceRules::Markup => {\n            decide_heuristics(group, old, new)\n        }\n    }\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_rename_in_call_path_is_staged() {
    let root = repo("rename-call-path");
    let base = "fn extensions() -> Vec<&'static str> {\n    let mut result = Vec::new();\n    for extension in crate::ascii::script_extensions() {\n        result.push(extension);\n    }\n    result\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn extensions() -> Vec<&'static str> {\n    let mut result = Vec::new();\n    for extension in crate::ascii::js_ts_extensions() {\n        result.push(extension);\n    }\n    result\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_local_parameter_function_type_and_field_renames_are_staged() {
    let root = repo("rename-rust-kinds");
    let base = "struct Entity {\n    old_field: u32,\n}\n\nfn old_function(old_param: Entity) -> u32 {\n    let old_local = old_param.old_field;\n    old_local + 1\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "struct Record {\n    new_field: u32,\n}\n\nfn new_function(new_param: Record) -> u32 {\n    let new_local = new_param.new_field;\n    new_local + 1\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn typescript_function_type_and_field_renames_are_staged() {
    let root = repo("rename-ts-kinds");
    let base = "interface OldShape {\n    old_field: string;\n}\n\nfunction old_function(value: OldShape) {\n    return value.old_field;\n}\n\nfunction caller() {\n    return old_function(item);\n}\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "interface NewShape {\n    new_field: string;\n}\n\nfunction new_function(value: NewShape) {\n    return value.new_field;\n}\n\nfunction caller() {\n    return new_function(item);\n}\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.ts"), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_rename_updates_occurrences_across_files() {
    let root = repo("rename-across-files");
    let base_rs = "pub fn old_name() -> u32 {\n    1\n}\n";
    let base_ts = "export function caller() {\n    return old_name();\n}\n";
    let base_use = "fn caller() -> u32 {\n    old_name()\n}\n";
    std::fs::write(root.join("a.rs"), base_rs).unwrap();
    std::fs::write(root.join("b.rs"), base_use).unwrap();
    git(&root, &["add", "a.rs", "b.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree_rs = "pub fn new_name() -> u32 {\n    1\n}\n";
    let worktree_use = "fn caller() -> u32 {\n    new_name()\n}\n";
    std::fs::write(root.join("a.rs"), worktree_rs).unwrap();
    std::fs::write(root.join("b.rs"), worktree_use).unwrap();
    let _ = base_ts;

    apply_plan(&root);
    assert_eq!(staged(&root, "a.rs"), worktree_rs);
    assert_eq!(staged(&root, "b.rs"), worktree_use);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_local_rename_leaves_same_name_in_other_function() {
    let root = repo("rename-local-scope");
    let base = "fn first() -> i32 {\n    let count = 1;\n    count + 1\n}\n\nfn second() -> i32 {\n    let count = 2;\n    count + 2\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn first() -> i32 {\n    let total = 1;\n    total + 1\n}\n\nfn second() -> i32 {\n    let count = 2;\n    count + 2\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_rename_in_mixed_hunk_stages_only_rename_and_signature() {
    let root = repo("rename-mixed-hunk");
    let base = "fn run(old_flag: bool) -> bool {\n    old_flag && check()\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run(new_flag: bool) -> bool {\n    new_flag || check()\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "fn run(new_flag: bool) -> bool {\n    new_flag && check()\n}\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_rename_to_existing_name_is_not_staged() {
    let root = repo("rename-conflict");
    let base = "fn other(total: i32) -> i32 {\n    total\n}\n\nfn run() -> i32 {\n    let count = 1;\n    count + 1\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn other(total: i32) -> i32 {\n    total\n}\n\nfn run() -> i32 {\n    let total = 1;\n    total + 1\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_rename_keeps_string_and_comment_unchanged() {
    let root = repo("rename-string-comment");
    let base = "fn label() -> &'static str {\n    // NOTE: old_name\n    let old_name = \"old_name\";\n    old_name\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn label() -> &'static str {\n    // NOTE: new_name\n    let new_name = \"new_name\";\n    new_name\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();
    let expected = "fn label() -> &'static str {\n    // NOTE: old_name\n    let new_name = \"old_name\";\n    new_name\n}\n";

    assert_eq!(stage_all(&root), expected);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_rename_does_not_touch_shorthand_or_unparsed_macro() {
    let root = repo("rename-shorthand-macro");
    let base = "fn run() -> u32 {\n    let point = Point { old_name };\n    sql!(SELECT old_name);\n    point.x\n}\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "fn run() -> u32 {\n    let point = Point { new_name };\n    sql!(SELECT new_name);\n    point.x\n}\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn typescript_rename_local_and_call_is_staged() {
    let root = repo("rename-ts-local-call");
    let base = "function source_rules() {\n\tconst count = 1;\n\treturn count + 1;\n}\n\nfunction caller() {\n\treturn source_rules();\n}\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "function source_rules() {\n\tconst total = 1;\n\treturn total + 1;\n}\n\nfunction caller() {\n\treturn source_rules();\n}\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.ts"), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn typescript_rename_to_existing_name_is_not_staged() {
    let root = repo("rename-ts-conflict");
    let base =
        "function run() {\n\tconst count = 1;\n\tconst total = 2;\n\treturn count + total;\n}\n";
    std::fs::write(root.join("a.ts"), base).unwrap();
    git(&root, &["add", "a.ts"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree =
        "function run() {\n\tconst total = 1;\n\tconst total = 2;\n\treturn total + total;\n}\n";
    std::fs::write(root.join("a.ts"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.ts"), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn typescript_rename_skips_shorthand_keys_labels_and_jsx() {
    let root = repo("rename-ts-boundaries");
    let base = "export function View({ title }: Props) {\n\tconst value = { old_shorthand };\n\tconst object = { old_key: 1 };\n\touter: for (const item of items) {\n\t\tbreak outer;\n\t}\n\treturn <button title={value}>run</button>;\n}\n";
    std::fs::write(root.join("a.tsx"), base).unwrap();
    git(&root, &["add", "a.tsx"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "export function View({ title }: Props) {\n\tconst value = { new_shorthand };\n\tconst object = { new_key: 1 };\n\tinner: for (const item of items) {\n\t\tbreak inner;\n\t}\n\treturn <a title={value}>run</a>;\n}\n";
    std::fs::write(root.join("a.tsx"), worktree).unwrap();

    assert_eq!(staged_after_plan(&root, "a.tsx"), base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rust_fallback_does_not_stage_pure_identifier_rename() {
    let root = repo("rename-fallback");
    let base = "let broken = ;\nlet old_flag = true;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "let broken = ;\nlet new_flag = true;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), base);
    let _ = std::fs::remove_dir_all(&root);
}
