use super::*;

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
