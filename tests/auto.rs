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
