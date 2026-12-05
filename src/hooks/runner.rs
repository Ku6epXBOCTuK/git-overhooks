use std::{
    env::current_exe,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use tracing::{debug, info};

use crate::{
    common::{HOOKS_DIR, app_dir, warn_user},
    error::AppError,
    git_util,
    hooks::{self, Check, HooksConfig},
};

#[derive(Debug)]
pub struct HookPaths {
    pub global: PathBuf,
    pub root: Option<PathBuf>,
    pub native_hooks: Option<PathBuf>,
}

impl HookPaths {
    pub fn discover() -> Result<Self, AppError> {
        let global = app_dir().join(HOOKS_DIR);
        let root = git_util::repo_root().ok();
        let native_hooks = root
            .as_deref()
            .map(git_util::absolute_git_dir)
            .transpose()?
            .map(|dir| dir.join("hooks"));

        Ok(Self {
            global,
            root,
            native_hooks,
        })
    }
}

enum Step {
    Builtin(Check),
    Script(PathBuf),
}

struct RepoContext {
    root: PathBuf,
    config: HooksConfig,
    key: String,
    path: String,
}

fn repo_context(root: &Path) -> Result<RepoContext, AppError> {
    Ok(RepoContext {
        root: root.to_path_buf(),
        config: HooksConfig::load_repo(root)?,
        key: hooks::repo_key(root),
        path: hooks::path_key(root),
    })
}

fn list_sorted_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .collect(),
        Err(_) => Vec::new(),
    };
    files.sort();
    files
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string()
}

/// NOTE: built-ins are keyed by their script names and share the sort order
/// with user scripts; files with those names are leftovers from old installs.
fn merge_global(
    builtins: impl IntoIterator<Item = Check>,
    scripts: impl IntoIterator<Item = PathBuf>,
) -> Vec<Step> {
    let mut named: Vec<(String, Step)> = builtins
        .into_iter()
        .map(|check| (check.script_name().to_string(), Step::Builtin(check)))
        .collect();

    for path in scripts {
        let name = file_name(&path);
        if Check::from_script(&name).is_some() {
            continue;
        }
        named.push((name, Step::Script(path)));
    }
    named.sort_by(|a, b| a.0.cmp(&b.0));
    named.into_iter().map(|(_, step)| step).collect()
}

/// NOTE: resolution order: global, husky, .git-hooks, native .git/hooks.
fn collect_steps(paths: &HookPaths, hook: &str) -> Result<Vec<Step>, AppError> {
    let global_dir = paths.global.join(format!("{hook}.d"));
    let builtins: Vec<Check> = paths.root.as_ref().map_or_else(Vec::new, |_| {
        Check::ALL
            .into_iter()
            .filter(|check| check.hook_name() == hook)
            .collect()
    });
    let mut steps = merge_global(builtins, list_sorted_files(&global_dir));

    let Some(root) = &paths.root else {
        return Ok(steps);
    };

    let husky_direct = root.join(".husky").join(hook);
    let husky_inner = root.join(".husky").join("_").join(hook);
    if husky_direct.is_file() {
        steps.push(Step::Script(husky_direct));
    } else if husky_inner.is_file() {
        steps.push(Step::Script(husky_inner));
    }

    let git_hooks = root.join(".git-hooks").join(hook);
    if git_hooks.is_file() {
        steps.push(Step::Script(git_hooks));
    }

    if let Some(hooks_dir) = &paths.native_hooks {
        let native = hooks_dir.join(hook);
        if native.is_file() {
            steps.push(Step::Script(native));
        }
    }

    Ok(steps)
}

fn resolve_sh() -> Result<PathBuf, AppError> {
    if !cfg!(windows) {
        return Ok(PathBuf::from("sh"));
    }

    if let Ok(output) = Command::new("where").arg("sh").output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Some(first) = stdout.lines().next() {
            let path = PathBuf::from(first.trim());
            if path.is_file() {
                return Ok(path);
            }
        }
    }

    if let Ok(output) = Command::new("where").arg("git").output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            let git_exe = PathBuf::from(line.trim());
            if let Some(git_root) = git_exe.ancestors().nth(2) {
                let sh = git_root.join("usr").join("bin").join("sh.exe");
                if sh.is_file() {
                    return Ok(sh);
                }
            }
        }
    }

    Err(AppError::ShNotFound)
}

#[cfg(unix)]
fn warn_if_not_executable(script: &Path) {
    if !crate::permissions::is_executable(script) {
        warn_user(format!(
            "{} is not executable; run `goh fix-perms <path>`",
            script.display()
        ));
    }
}

#[cfg(not(unix))]
fn warn_if_not_executable(_script: &Path) {}

fn run_script(sh: &Path, script: &Path, args: &[String], goh_bin: &Path) -> Result<(), AppError> {
    debug!("Run script: {}", script.display());
    let script_str = script.to_string_lossy().replace('\\', "/");

    let status = Command::new(sh)
        .arg(&script_str)
        .args(args)
        .env("GOH_BIN", goh_bin)
        .status()
        .map_err(|err| AppError::Unknown(format!("failed to run {}: {err}", script.display())))?;

    if !status.success() {
        let code = status.code().unwrap_or(1);
        info!("Script failed with code {code}: {}", script.display());
        return Err(AppError::HookFailed(code));
    }

    Ok(())
}

pub fn run(paths: &HookPaths, hook: &str, args: &[String]) -> Result<(), AppError> {
    info!("Hook: {hook}");

    let steps = collect_steps(paths, hook)?;
    if steps.is_empty() {
        info!("no scripts for hook: {hook}");
        return Ok(());
    }
    if paths.root.is_none() {
        warn_user("no git repository: only global scripts are run");
    }

    let repo = paths.root.as_deref().map(repo_context).transpose()?;

    let has_scripts = steps.iter().any(|step| matches!(step, Step::Script(_)));
    let sh = has_scripts.then(resolve_sh).transpose()?;
    let goh_bin = has_scripts.then(current_exe).transpose()?;

    for step in steps {
        match step {
            Step::Builtin(check) => {
                let repo = repo
                    .as_ref()
                    .expect("builtins are collected only with a root");
                if repo.config.is_disabled(&repo.key, &repo.path, check) {
                    debug!("Ignore {} for {}", check.name(), repo.key);
                    warn_user(format!("{}: ignored", check.name()));
                    continue;
                }
                check.run(&repo.root)?;
            }
            Step::Script(script) => {
                warn_if_not_executable(&script);
                let sh = sh.as_ref().expect("sh is resolved when scripts exist");
                let goh_bin = goh_bin
                    .as_ref()
                    .expect("goh_bin is resolved when scripts exist");
                run_script(sh, &script, args, goh_bin)?;
            }
        }
    }

    info!("All hooks ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        paths: HookPaths,
        hook: String,
        log: PathBuf,
        base: PathBuf,
    }

    impl Fixture {
        fn new(test: &str, hook: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("goh-runner-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&base);
            let global = base.join("hooks.d");
            fs::create_dir_all(global.join(format!("{hook}.d"))).unwrap();
            Self {
                paths: HookPaths {
                    global,
                    root: None,
                    native_hooks: None,
                },
                hook: hook.to_string(),
                log: base.join("log"),
                base,
            }
        }

        fn global_dir(&self) -> PathBuf {
            self.paths.global.join(format!("{}.d", self.hook))
        }

        fn script(&self, dir: &Path, name: &str, label: &str) {
            let log = self.log.to_string_lossy().replace('\\', "/");
            fs::write(
                dir.join(name),
                format!("printf '{label}:%s\\n' \"$*\" >> '{log}'\n"),
            )
            .unwrap();
        }

        fn global_script(&self, name: &str, label: &str) {
            self.script(&self.global_dir(), name, label);
        }

        fn output(&self) -> String {
            fs::read_to_string(&self.log).unwrap_or_default()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn scripts_run_in_name_order_and_receive_arguments() {
        let fixture = Fixture::new("order", "pre-push");
        fixture.global_script("01-second.sh", "second");
        fixture.global_script("00-first.sh", "first");

        let result = run(
            &fixture.paths,
            "pre-push",
            &["alpha".to_string(), "beta".to_string()],
        );

        assert!(result.is_ok(), "{result:?}");
        assert_eq!(fixture.output(), "first:alpha beta\nsecond:alpha beta\n");
    }

    #[test]
    fn failing_script_returns_its_code_and_stops_the_chain() {
        let fixture = Fixture::new("failure", "pre-push");
        fs::write(fixture.global_dir().join("00-fail.sh"), "exit 7\n").unwrap();
        fixture.global_script("01-later.sh", "later");

        let error = run(&fixture.paths, "pre-push", &[]).unwrap_err();

        assert!(matches!(error, AppError::HookFailed(7)), "{error}");
        assert_eq!(fixture.output(), "");
    }

    #[test]
    fn scripts_from_each_source_run_in_order() {
        let mut fixture = Fixture::new("sources", "pre-push");
        fixture.global_script("00-global.sh", "global");
        let root = fixture.base.join("worktree");
        let native = fixture.base.join("git-hooks");
        for dir in [root.join(".husky"), root.join(".git-hooks"), native.clone()] {
            fs::create_dir_all(&dir).unwrap();
        }
        fixture.script(&root.join(".husky"), "pre-push", "husky");
        fixture.script(&root.join(".git-hooks"), "pre-push", "git-hooks");
        fixture.script(&native, "pre-push", "native");
        fixture.paths.root = Some(root);
        fixture.paths.native_hooks = Some(native);

        let result = run(&fixture.paths, "pre-push", &[]);

        assert!(result.is_ok(), "{result:?}");
        assert_eq!(fixture.output(), "global:\nhusky:\ngit-hooks:\nnative:\n");
    }
}
