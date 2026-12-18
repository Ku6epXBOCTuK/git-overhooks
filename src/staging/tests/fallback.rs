use super::*;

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
