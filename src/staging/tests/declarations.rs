use super::*;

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
fn duplicate_import_deletion_is_staged() {
    let root = repo("duplicate-import-delete");
    let base = "use std::collections::BTreeMap;\nuse std::path::Path;\nuse std::path::Path;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "use std::collections::BTreeMap;\nuse std::path::Path;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn duplicate_import_addition_is_staged() {
    let root = repo("duplicate-import-add");
    let base = "use std::path::Path;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "use std::path::Path;\nuse std::path::Path;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn duplicate_import_deletion_in_middle_is_staged() {
    let root = repo("duplicate-import-middle");
    let base = "use std::collections::BTreeMap;\nuse std::path::Path;\nuse std::path::Path;\nuse std::fmt::Debug;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "use std::collections::BTreeMap;\nuse std::path::Path;\nuse std::fmt::Debug;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn duplicate_import_replacement_is_staged() {
    let root = repo("duplicate-import-replace");
    let base = "use std::path::Path;\nuse std::path::Path;\n";
    std::fs::write(root.join("a.rs"), base).unwrap();
    git(&root, &["add", "a.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree = "use std::path::Path;\nuse std::collections::BTreeMap;\n";
    std::fs::write(root.join("a.rs"), worktree).unwrap();

    assert_eq!(stage_all(&root), worktree);
    let _ = std::fs::remove_dir_all(&root);
}
