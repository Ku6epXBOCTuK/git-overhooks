use super::*;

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
    let base_use = "fn caller() -> u32 {\n    old_name()\n}\n";
    std::fs::write(root.join("a.rs"), base_rs).unwrap();
    std::fs::write(root.join("b.rs"), base_use).unwrap();
    git(&root, &["add", "a.rs", "b.rs"]);
    git(&root, &["commit", "-qm", "base"]);
    let worktree_rs = "pub fn new_name() -> u32 {\n    1\n}\n";
    let worktree_use = "fn caller() -> u32 {\n    new_name()\n}\n";
    std::fs::write(root.join("a.rs"), worktree_rs).unwrap();
    std::fs::write(root.join("b.rs"), worktree_use).unwrap();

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
