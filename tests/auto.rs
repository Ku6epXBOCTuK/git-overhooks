use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("git output is utf-8")
        .trim_end()
        .to_string()
}

fn repo(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("goh-auto-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create temp repo");
    git(&root, &["init", "-q"]);
    git(&root, &["config", "user.email", "test@example.com"]);
    git(&root, &["config", "user.name", "Test User"]);
    let hooks = root.join("hooks");
    fs::create_dir_all(&hooks).expect("create hooks dir");
    git(
        &root,
        &["config", "core.hooksPath", &hooks.to_string_lossy()],
    );
    root
}

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, content).expect("write file");
}

fn remove(root: &Path, path: &str) {
    fs::remove_file(root.join(path)).expect("remove file");
}

fn commit_all(root: &Path) {
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "base"]);
}

fn auto(root: &Path, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_goh"))
        .arg("auto")
        .args(args)
        .current_dir(root)
        .output()
        .expect("run goh auto");
    assert!(
        output.status.success(),
        "goh auto {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("goh output is utf-8")
}

fn cleanup(root: &Path) {
    let _ = fs::remove_dir_all(root);
}

fn fixture_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/auto")
        .join(name)
}

fn copy_tree(from: &Path, to: &Path) {
    for entry in
        fs::read_dir(from).unwrap_or_else(|error| panic!("read {}: {error}", from.display()))
    {
        let entry = entry.expect("read fixture entry");
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            fs::create_dir_all(&target).expect("create fixture directory");
            copy_tree(&path, &target);
        } else {
            fs::copy(&path, &target).expect("copy fixture file");
        }
    }
}

fn fixture_repo(name: &str) -> PathBuf {
    let root = repo(&format!("fixture-{name}"));
    let dir = fixture_dir(name);
    copy_tree(&dir.join("base"), &root);
    commit_all(&root);
    copy_tree(&dir.join("worktree"), &root);
    root
}

fn fixture_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn assert_staged_from(root: &Path, path: &str, fixture: &str, dir: &str) {
    let expected = fixture_text(&fixture_dir(fixture).join(dir).join(path));
    assert_eq!(
        staged(root, path).as_deref(),
        Some(expected.as_str()),
        "{path}"
    );
}

fn staged(root: &Path, path: &str) -> Option<String> {
    let output = Command::new("git")
        .args(["show", &format!(":{path}")])
        .current_dir(root)
        .output()
        .expect("run git show");
    output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).expect("staged content is utf-8"))
}

#[test]
fn manifests_and_lock_files_are_staged_whole() {
    let root = repo("whole-files");
    let files = [
        "Cargo.toml",
        "Cargo.lock",
        "package.json",
        "pnpm-lock.yaml",
        "package-lock.json",
        "yarn.lock",
        "pyproject.toml",
        "poetry.lock",
        "uv.lock",
        "go.mod",
        "go.sum",
        "Gemfile.lock",
        "nested/package/app/package.json",
    ];
    for file in files {
        write(&root, file, "alpha\n");
    }
    write(&root, "README.md", "old prose\nkeep line\n");
    write(&root, "config.toml", "old = 1\n");
    commit_all(&root);

    for file in files {
        write(&root, file, "alpha\nextra line\n");
    }
    write(&root, "README.md", "new prose\nkeep line\nadded line\n");
    write(&root, "config.toml", "old = 1\nnew = 2\n");

    let output = auto(&root, &[]);
    assert!(
        output.contains(&format!("{} whole file(s)", files.len())),
        "{output}"
    );
    for file in files {
        assert_eq!(
            staged(&root, file).as_deref(),
            Some("alpha\nextra line\n"),
            "{file}"
        );
    }
    assert_eq!(
        staged(&root, "README.md").as_deref(),
        Some("old prose\nkeep line\n")
    );
    assert_eq!(staged(&root, "config.toml").as_deref(), Some("old = 1\n"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn deletion_rename_and_new_manifest_are_staged() {
    let root = repo("delete-rename-new");
    write(&root, "Cargo.lock", "lock\n");
    write(&root, "README.md", "readme\n");
    write(&root, "src/lib.rs", "fn main() {}\n");
    write(&root, "packages/a/Cargo.toml", "[package]\nname = \"a\"\n");
    commit_all(&root);

    remove(&root, "Cargo.lock");
    remove(&root, "README.md");
    remove(&root, "src/lib.rs");
    remove(&root, "packages/a/Cargo.toml");
    write(&root, "packages/b/Cargo.toml", "[package]\nname = \"a\"\n");
    write(&root, "packages/c/package.json", "{}\n");

    let output = auto(&root, &[]);
    assert!(output.contains("4 deleted"), "{output}");
    assert!(output.contains("2 whole file(s)"), "{output}");
    assert_eq!(staged(&root, "Cargo.lock"), None);
    assert_eq!(staged(&root, "README.md"), None);
    assert_eq!(staged(&root, "src/lib.rs"), None);
    assert_eq!(staged(&root, "packages/a/Cargo.toml"), None);
    assert_eq!(
        staged(&root, "packages/b/Cargo.toml").as_deref(),
        Some("[package]\nname = \"a\"\n")
    );
    assert_eq!(
        staged(&root, "packages/c/package.json").as_deref(),
        Some("{}\n")
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn dry_run_leaves_the_index_unchanged() {
    let root = repo("dry-run");
    write(&root, "Cargo.toml", "old\n");
    write(&root, "README.md", "old\n");
    write(&root, "gone.txt", "gone\n");
    commit_all(&root);

    write(&root, "Cargo.toml", "old\nnew\n");
    write(&root, "README.md", "new\n");
    remove(&root, "gone.txt");
    write(&root, "new/package.json", "{}\n");

    let output = auto(&root, &["--dry-run"]);
    assert!(output.contains("would be staged"), "{output}");
    assert_eq!(staged(&root, "Cargo.toml").as_deref(), Some("old\n"));
    assert_eq!(staged(&root, "README.md").as_deref(), Some("old\n"));
    assert_eq!(staged(&root, "gone.txt").as_deref(), Some("gone\n"));
    assert_eq!(staged(&root, "new/package.json"), None);

    auto(&root, &[]);
    assert_eq!(staged(&root, "Cargo.toml").as_deref(), Some("old\nnew\n"));
    assert_eq!(staged(&root, "README.md").as_deref(), Some("old\n"));
    assert_eq!(staged(&root, "gone.txt"), None);
    assert_eq!(staged(&root, "new/package.json").as_deref(), Some("{}\n"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn source_uses_syntax_and_markup_uses_heuristics() {
    let root = repo("syntax-and-markup");
    let base = "fn run(entity: &Entity) {\n    let value = entity.field1;\n    if a > b {\n        use_value(value);\n    }\n}\n";
    write(&root, "src/lib.rs", base);
    write(&root, "web/index.html", "<p>hello(a, b)</p>\n");
    commit_all(&root);

    let worktree = "fn run(entity: &Entity) {\n    let value = entity.field2.field1;\n    if a < b {\n        use_value(value);\n    }\n}\n";
    let expected = "fn run(entity: &Entity) {\n    let value = entity.field2.field1;\n    if a > b {\n        use_value(value);\n    }\n}\n";
    write(&root, "src/lib.rs", worktree);
    write(&root, "web/index.html", "<p>hello(a, c)</p>\n");

    auto(&root, &[]);
    assert_eq!(staged(&root, "src/lib.rs").as_deref(), Some(expected));
    assert_eq!(
        staged(&root, "web/index.html").as_deref(),
        Some("<p>hello(a, c)</p>\n")
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn manifests_and_new_files_from_workspace_are_staged() {
    let name = "manifests_and_new_files";
    let root = fixture_repo(name);
    let output = auto(&root, &[]);
    assert!(output.contains("4 whole file(s)"), "{output}");
    assert!(output.contains("0 change(s) staged, 0 skipped"), "{output}");
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "crates/core/Cargo.toml",
        "crates/identity/Cargo.toml",
    ] {
        assert_staged_from(&root, path, name, "worktree");
    }
    assert_staged_from(&root, "README.md", name, "base");
    assert_eq!(staged(&root, "crates/identity/src/lib.rs"), None);

    cleanup(&root);
}

#[test]
fn rust_module_and_import_lists_are_staged() {
    let name = "rust_use_and_module_lists";
    let root = fixture_repo(name);
    let output = auto(&root, &[]);
    assert!(output.contains("4 change(s) staged, 0 skipped"), "{output}");
    assert_staged_from(&root, "crates/core/src/lib.rs", name, "worktree");

    cleanup(&root);
}

#[test]
fn rust_signature_and_call_argument_edits_are_staged() {
    let name = "rust_signature_and_call_arguments";
    let root = fixture_repo(name);
    let output = auto(&root, &[]);
    assert!(output.contains("4 change(s) staged, 0 skipped"), "{output}");
    assert_staged_from(&root, "crates/core/src/documents/mod.rs", name, "worktree");

    cleanup(&root);
}

#[test]
fn rust_mixed_hunk_stages_signature_only() {
    let name = "rust_mixed_new_statements";
    let root = fixture_repo(name);
    let output = auto(&root, &[]);
    assert!(output.contains("1 change(s) staged, 1 skipped"), "{output}");
    assert_staged_from(&root, "crates/core/src/documents/mod.rs", name, "expected");

    cleanup(&root);
}

#[test]
fn rust_enum_variants_and_array_elements_are_staged() {
    let name = "rust_enum_and_array_edits";
    let root = fixture_repo(name);
    let output = auto(&root, &[]);
    assert!(output.contains("3 change(s) staged, 1 skipped"), "{output}");
    assert_staged_from(&root, "crates/core/src/common/error.rs", name, "expected");

    cleanup(&root);
}

#[test]
fn typescript_new_function_and_object_field_leave_logic_unstaged() {
    let name = "typescript_new_helpers";
    let root = fixture_repo(name);
    let output = auto(&root, &[]);
    assert!(output.contains("0 change(s) staged, 2 skipped"), "{output}");
    assert_staged_from(&root, "src/lib/api/auth/session.ts", name, "expected");
    assert_staged_from(&root, "src/lib/api/auth/routing.spec.ts", name, "base");

    cleanup(&root);
}

#[test]
fn duplicate_import_deletion_is_staged() {
    let root = repo("duplicate-import-delete");
    let base = "use std::collections::BTreeMap;\nuse std::path::Path;\nuse std::path::Path;\n";
    let worktree = "use std::collections::BTreeMap;\nuse std::path::Path;\n";
    write(&root, "src/lib.rs", base);
    commit_all(&root);

    write(&root, "src/lib.rs", worktree);
    let output = auto(&root, &[]);
    assert!(output.contains("1 change(s) staged, 0 skipped"), "{output}");
    assert_eq!(staged(&root, "src/lib.rs").as_deref(), Some(worktree));

    cleanup(&root);
}

#[test]
fn svelte_heuristics_stage_import_and_skip_new_logic() {
    let name = "svelte_heuristics";
    let root = fixture_repo(name);
    let output = auto(&root, &[]);
    assert!(output.contains("1 change(s) staged, 3 skipped"), "{output}");
    assert_staged_from(
        &root,
        "src/lib/components/auth/SessionControl.svelte",
        name,
        "expected",
    );

    cleanup(&root);
}
