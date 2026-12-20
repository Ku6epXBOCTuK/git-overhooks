use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Output},
};

use libtest_mimic::{Arguments, Failed, Trial};

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let args = Arguments::from_args();
    let mut tests = Vec::new();

    for name in fixture_cases()? {
        let case = name.clone();
        tests.push(Trial::test(name, move || {
            run_fixture(&case).map_err(Failed::from)
        }));
    }

    tests.extend(cli_tests());
    Ok(libtest_mimic::run(&args, tests).exit_code())
}

struct TempRepo {
    root: PathBuf,
}

impl TempRepo {
    fn new(name: &str) -> Result<Self, String> {
        let root = std::env::temp_dir().join(format!("goh-auto-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).map_err(|error| format!("create {}: {error}", root.display()))?;
        let repo = Self { root };
        repo.git(&["init", "-q"])?;
        repo.git(&["config", "user.email", "test@example.com"])?;
        repo.git(&["config", "user.name", "Test User"])?;
        let hooks = repo.root.join("hooks");
        fs::create_dir_all(&hooks)
            .map_err(|error| format!("create {}: {error}", hooks.display()))?;
        repo.git(&["config", "core.hooksPath", &hooks.to_string_lossy()])?;
        Ok(repo)
    }

    fn git(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        Ok(run_git(&self.root, args)?.stdout)
    }

    fn stage_and_commit(&self) -> Result<(), String> {
        self.git(&["add", "-A"])?;
        self.git(&["commit", "--allow-empty", "-qm", "base"])?;
        Ok(())
    }

    fn write(&self, path: &str, content: &str) -> Result<(), String> {
        write_file(&self.root.join(path), content.as_bytes())
    }

    fn remove(&self, path: &str) -> Result<(), String> {
        fs::remove_file(self.root.join(path)).map_err(|error| format!("remove {path}: {error}"))
    }

    fn auto(&self, args: &[&str]) -> Result<String, String> {
        let output = Command::new(env!("CARGO_BIN_EXE_goh"))
            .arg("auto")
            .args(args)
            .current_dir(&self.root)
            .output()
            .map_err(|error| format!("run goh auto {args:?}: {error}"))?;

        if !output.status.success() {
            return Err(format!(
                "goh auto {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }

        String::from_utf8(output.stdout)
            .map_err(|error| format!("goh stdout is not utf-8: {error}"))
    }

    fn staged(&self, path: &str) -> Result<Option<String>, String> {
        let output = Command::new("git")
            .args(["show", &format!(":{path}")])
            .current_dir(&self.root)
            .output()
            .map_err(|error| format!("run git show {path}: {error}"))?;

        if !output.status.success() {
            return Ok(None);
        }

        String::from_utf8(output.stdout)
            .map(Some)
            .map_err(|error| format!("staged {path} is not utf-8: {error}"))
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn run_git(root: &Path, args: &[&str]) -> Result<Output, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| format!("run git {args:?}: {error}"))?;

    if !output.status.success() {
        return Err(format!(
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(output)
}

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/auto")
}

fn fixture_cases() -> Result<Vec<String>, String> {
    let root = fixture_root();
    let entries =
        fs::read_dir(&root).map_err(|error| format!("read {}: {error}", root.display()))?;
    let mut names = Vec::new();

    for entry in entries {
        let entry = entry.map_err(|error| format!("read fixture entry: {error}"))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("read fixture type: {error}"))?;

        if !file_type.is_dir() {
            continue;
        }

        let name = entry
            .file_name()
            .into_string()
            .map_err(|name| format!("fixture name is not utf-8: {}", name.to_string_lossy()))?;
        names.push(name);
    }

    names.sort();
    Ok(names)
}

fn run_fixture(name: &str) -> Result<(), String> {
    let dir = fixture_root().join(name);

    for tree in ["base", "worktree", "expected"] {
        let path = dir.join(tree);

        if !path.is_dir() {
            return Err(format!(
                "fixture {name}: missing {tree}/ directory at {}",
                path.display()
            ));
        }
    }

    let repo = TempRepo::new(&format!("fixture-{name}"))?;
    copy_tree(&dir.join("base"), &repo.root)?;
    repo.stage_and_commit()?;
    replace_tree(&repo.root, &dir.join("worktree"))?;

    let output = Command::new(env!("CARGO_BIN_EXE_goh"))
        .arg("auto")
        .current_dir(&repo.root)
        .output()
        .map_err(|error| format!("fixture {name}: run goh auto: {error}"))?;

    if !output.status.success() {
        return Err(format!(
            "fixture {name}: goh auto failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let actual = repo.root.join("actual-index");
    materialize_index(&repo.root, &actual)?;
    let expected = dir.join("expected");
    let expected_files = tree_files(&expected)?;
    let actual_files = tree_files(&actual)?;

    let mut problems = Vec::new();
    let expected_paths: BTreeSet<&String> = expected_files.keys().collect();
    let actual_paths: BTreeSet<&String> = actual_files.keys().collect();

    for path in expected_paths.difference(&actual_paths) {
        problems.push(format!("missing from index: {path}"));
    }

    for path in actual_paths.difference(&expected_paths) {
        problems.push(format!("unexpected in index: {path}"));
    }

    for path in expected_paths.intersection(&actual_paths) {
        let expected_bytes = fs::read(&expected_files[*path])
            .map_err(|error| format!("read {}: {error}", expected_files[*path].display()))?;
        let actual_bytes = fs::read(&actual_files[*path])
            .map_err(|error| format!("read {}: {error}", actual_files[*path].display()))?;

        if expected_bytes != actual_bytes {
            problems.push(format!("content differs: {path}"));
        }
    }

    if problems.is_empty() {
        return Ok(());
    }

    let diffs = failure_diffs(&repo.root, &dir.join("base"), &expected, &actual);
    let mut message = format!("fixture {name}: index differs from expected\n");

    for problem in &problems {
        message.push_str(problem);
        message.push('\n');
    }

    message.push_str(&diffs);
    Err(message)
}

fn failure_diffs(repo: &Path, base: &Path, expected: &Path, actual: &Path) -> String {
    let diff_root = repo.join("diff");

    if fs::create_dir_all(&diff_root).is_err() {
        return String::new();
    }

    let mut text = String::new();

    for (label, from, to) in [
        ("base -> expected", base, expected),
        ("expected -> actual", expected, actual),
    ] {
        let from_target = diff_root.join("from");
        let to_target = diff_root.join("to");
        let _ = fs::remove_dir_all(&from_target);
        let _ = fs::remove_dir_all(&to_target);

        if copy_tree(from, &from_target).is_err() || copy_tree(to, &to_target).is_err() {
            continue;
        }

        let output = Command::new("git")
            .args(["diff", "--no-index", "--no-color", "--", "from", "to"])
            .current_dir(&diff_root)
            .output();

        if let Ok(output) = output {
            let rendered = String::from_utf8_lossy(&output.stdout);
            text.push_str("--- ");
            text.push_str(label);
            text.push_str(" ---\n");
            text.push_str(&rendered);
            text.push('\n');
        }
    }

    text
}

fn materialize_index(root: &Path, target: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(target);
    fs::create_dir_all(target).map_err(|error| format!("create {}: {error}", target.display()))?;
    let listed = run_git(root, &["ls-files", "-z"])?;

    for raw in listed.stdout.split(|byte| *byte == 0) {
        if raw.is_empty() {
            continue;
        }

        let path = std::str::from_utf8(raw)
            .map_err(|error| format!("index path is not utf-8: {error}"))?
            .to_string();
        let content = run_git(root, &["show", &format!(":{path}")])?;
        write_file(&target.join(&path), &content.stdout)?;
    }

    Ok(())
}

fn tree_files(root: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    fn visit(root: &Path, dir: &Path, files: &mut BTreeMap<String, PathBuf>) -> Result<(), String> {
        let entries =
            fs::read_dir(dir).map_err(|error| format!("read {}: {error}", dir.display()))?;

        for entry in entries {
            let entry = entry.map_err(|error| format!("read {}: {error}", dir.display()))?;
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| format!("read {}: {error}", path.display()))?;

            if file_type.is_dir() {
                visit(root, &path, files)?;
            } else {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|error| format!("strip {}: {error}", path.display()))?
                    .to_string_lossy()
                    .replace('\\', "/");
                files.insert(relative, path);
            }
        }

        Ok(())
    }

    let mut files = BTreeMap::new();
    visit(root, root, &mut files)?;
    Ok(files)
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    let entries =
        fs::read_dir(from).map_err(|error| format!("read {}: {error}", from.display()))?;

    for entry in entries {
        let entry = entry.map_err(|error| format!("read {}: {error}", from.display()))?;
        let path = entry.path();
        let target = to.join(entry.file_name());
        let file_type = entry
            .file_type()
            .map_err(|error| format!("read {}: {error}", path.display()))?;

        if file_type.is_dir() {
            fs::create_dir_all(&target)
                .map_err(|error| format!("create {}: {error}", target.display()))?;
            copy_tree(&path, &target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("create {}: {error}", parent.display()))?;
            }

            let content =
                fs::read(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
            fs::write(&target, content).map_err(|error| {
                format!(
                    "write {} from {}: {error}",
                    target.display(),
                    path.display()
                )
            })?;
        }
    }

    Ok(())
}

fn replace_tree(root: &Path, from: &Path) -> Result<(), String> {
    let entries =
        fs::read_dir(root).map_err(|error| format!("read {}: {error}", root.display()))?;

    for entry in entries {
        let entry = entry.map_err(|error| format!("read {}: {error}", root.display()))?;
        let name = entry.file_name();

        if name == ".git" || name == "hooks" {
            continue;
        }

        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("read {}: {error}", path.display()))?;

        if file_type.is_dir() {
            fs::remove_dir_all(&path)
                .map_err(|error| format!("remove {}: {error}", path.display()))?;
        } else {
            fs::remove_file(&path)
                .map_err(|error| format!("remove {}: {error}", path.display()))?;
        }
    }

    copy_tree(from, root)
}

fn write_file(path: &Path, content: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }

    fs::write(path, content).map_err(|error| format!("write {}: {error}", path.display()))
}

fn cli_tests() -> Vec<Trial> {
    vec![
        Trial::test("manifests_and_lock_files_are_staged_whole", || {
            manifests_and_lock_files_are_staged_whole().map_err(Failed::from)
        }),
        Trial::test("dry_run_leaves_the_index_unchanged", || {
            dry_run_leaves_the_index_unchanged().map_err(Failed::from)
        }),
        Trial::test("auto_reports_summary_counts", || {
            auto_reports_summary_counts().map_err(Failed::from)
        }),
    ]
}

fn manifests_and_lock_files_are_staged_whole() -> Result<(), String> {
    let repo = TempRepo::new("whole-files")?;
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
        repo.write(file, "alpha\n")?;
    }

    repo.write("README.md", "old prose\nkeep line\n")?;
    repo.write("config.toml", "old = 1\n")?;
    repo.stage_and_commit()?;

    for file in files {
        repo.write(file, "alpha\nextra line\n")?;
    }

    repo.write("README.md", "new prose\nkeep line\nadded line\n")?;
    repo.write("config.toml", "old = 1\nnew = 2\n")?;

    let output = repo.auto(&[])?;
    let whole = format!("{} whole file(s)", files.len());
    check_output(&output, &whole)?;

    for file in files {
        check_staged(&repo, file, Some("alpha\nextra line\n"))?;
    }

    check_staged(&repo, "README.md", Some("old prose\nkeep line\n"))?;
    check_staged(&repo, "config.toml", Some("old = 1\n"))?;
    Ok(())
}

fn dry_run_leaves_the_index_unchanged() -> Result<(), String> {
    let repo = TempRepo::new("dry-run")?;
    repo.write("Cargo.toml", "old\n")?;
    repo.write("README.md", "old\n")?;
    repo.write("gone.txt", "gone\n")?;
    repo.stage_and_commit()?;

    repo.write("Cargo.toml", "old\nnew\n")?;
    repo.write("README.md", "new\n")?;
    repo.remove("gone.txt")?;
    repo.write("new/package.json", "{}\n")?;

    let output = repo.auto(&["--dry-run"])?;
    check_output(
        &output,
        "[goh] auto: 1 deleted, 2 whole file(s), 0 change(s) would be staged, 0 skipped",
    )?;
    check_staged(&repo, "Cargo.toml", Some("old\n"))?;
    check_staged(&repo, "README.md", Some("old\n"))?;
    check_staged(&repo, "gone.txt", Some("gone\n"))?;
    check_staged(&repo, "new/package.json", None)?;

    let output = repo.auto(&[])?;
    check_output(
        &output,
        "[goh] auto: 1 deleted, 2 whole file(s), 0 change(s) staged, 0 skipped",
    )?;
    check_staged(&repo, "Cargo.toml", Some("old\nnew\n"))?;
    check_staged(&repo, "README.md", Some("old\n"))?;
    check_staged(&repo, "gone.txt", None)?;
    check_staged(&repo, "new/package.json", Some("{}\n"))?;
    Ok(())
}

fn auto_reports_summary_counts() -> Result<(), String> {
    let repo = TempRepo::new("summary")?;
    repo.write("Cargo.toml", "old\n")?;
    repo.write("gone.txt", "gone\n")?;
    repo.write(
        "a.rs",
        "fn run(entity: &Entity) {\n    let value = entity.field1;\n    let keep = 1;\n    if a > b {\n        keep();\n    }\n}\n",
    )?;
    repo.stage_and_commit()?;

    repo.write("Cargo.toml", "old\nnew\n")?;
    repo.remove("gone.txt")?;
    repo.write("new/package.json", "{}\n")?;
    repo.write(
        "a.rs",
        "fn run(entity: &Entity) {\n    let value = entity.field2.field1;\n    let keep = 1;\n    if a < b {\n        keep();\n    }\n}\n",
    )?;

    let output = repo.auto(&[])?;
    check_output(
        &output,
        "[goh] auto: 1 deleted, 2 whole file(s), 1 change(s) staged, 1 skipped",
    )?;
    Ok(())
}

fn check_output(output: &str, expected: &str) -> Result<(), String> {
    if output.contains(expected) {
        Ok(())
    } else {
        Err(format!(
            "expected output to contain {expected:?}, got: {output}"
        ))
    }
}

fn check_staged(repo: &TempRepo, path: &str, expected: Option<&str>) -> Result<(), String> {
    let actual = repo.staged(path)?;

    if actual.as_deref() == expected {
        Ok(())
    } else {
        Err(format!("{path}: expected {expected:?}, got {actual:?}"))
    }
}
