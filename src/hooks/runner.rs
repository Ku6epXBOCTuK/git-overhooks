use std::{path::Path, process::Command};

use tracing::{debug, info};

use crate::{
    common::{AppPaths, warn_user},
    error::{AppError, FailureCode},
    hooks::{Builtin, sources::HookPaths},
};

mod steps;

use steps::{Shell, Step, collect_steps};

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

fn run_script(shell: &Shell, script: &Path, args: &[String]) -> Result<(), AppError> {
    debug!("Run script: {}", script.display());
    let script_str = script.to_string_lossy().replace('\\', "/");

    let status = Command::new(&shell.sh)
        .arg(&script_str)
        .args(args)
        .env("GOH_BIN", &shell.goh_bin)
        .status()
        .map_err(|err| AppError::Unknown(format!("failed to run {}: {err}", script.display())))?;

    if !status.success() {
        let code = FailureCode::from_status(status);
        info!("Script failed with code {code}: {}", script.display());
        return Err(AppError::HookFailed(code));
    }

    Ok(())
}

pub(crate) fn run(
    paths: &HookPaths,
    hook: &str,
    args: &[String],
    app: &AppPaths,
) -> Result<(), AppError> {
    info!("Hook: {hook}");

    let steps = collect_steps(paths, hook, app)?;
    if steps.is_empty() {
        info!("no scripts for hook: {hook}");
        return Ok(());
    }
    if paths.root.is_none() {
        warn_user("no git repository: only global scripts are run");
    }

    for step in steps {
        match step {
            Step::Builtin { builtin, repo } => {
                if repo.config.is_disabled(&repo.key, &repo.path, builtin) {
                    debug!("Ignore {} for {}", builtin.name(), repo.key);
                    warn_user(format!("{}: ignored", builtin.name()));
                    continue;
                }
                match builtin {
                    Builtin::Check(check) => check.run(&repo.root, app)?,
                    Builtin::Action(action) => {
                        if let Err(err) = action.run(&repo.root, app) {
                            warn_user(format!("{}: {err}", action.name()));
                        }
                    }
                }
            }
            Step::Script { path, shell } => {
                warn_if_not_executable(&path);
                run_script(&shell, &path, args)?;
            }
        }
    }

    info!("All hooks ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use crate::common::REPO_HOOKS_DIR;
    use crate::hooks::sources::hook_dir;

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
                    local: None,
                    project: None,
                    root: None,
                    native_hooks: None,
                },
                hook: hook.to_string(),
                log: base.join("log"),
                base,
            }
        }

        fn global_dir(&self) -> PathBuf {
            hook_dir(&self.paths.global, &self.hook)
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
            &crate::common::test_app("runner"),
        );

        assert!(result.is_ok(), "{result:?}");
        assert_eq!(fixture.output(), "first:alpha beta\nsecond:alpha beta\n");
    }

    #[test]
    fn failing_script_returns_its_code_and_stops_the_chain() {
        let fixture = Fixture::new("failure", "pre-push");
        fs::write(fixture.global_dir().join("00-fail.sh"), "exit 7\n").unwrap();
        fixture.global_script("01-later.sh", "later");

        let error = run(
            &fixture.paths,
            "pre-push",
            &[],
            &crate::common::test_app("runner"),
        )
        .unwrap_err();

        assert!(
            matches!(error, AppError::HookFailed(code) if code.get() == 7),
            "{error}"
        );
        assert_eq!(fixture.output(), "");
    }

    #[test]
    fn script_only_hook_does_not_read_project_config() {
        let mut fixture = Fixture::new("config", "pre-push");
        fixture.global_script("00-global.sh", "global");
        let root = fixture.base.join("worktree");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join(crate::common::CONFIG_FILE),
            "[hooks]\ndisabled = [\"unknown\"]\n",
        )
        .unwrap();
        fixture.paths.root = Some(root);

        let result = run(
            &fixture.paths,
            "pre-push",
            &[],
            &crate::common::test_app("runner"),
        );

        assert!(result.is_ok(), "{result:?}");
        assert_eq!(fixture.output(), "global:\n");
    }

    #[test]
    fn scripts_from_each_source_run_in_order() {
        let mut fixture = Fixture::new("sources", "pre-push");
        fixture.global_script("00-global.sh", "global");
        let root = fixture.base.join("worktree");
        let local = fixture.base.join("local").join(REPO_HOOKS_DIR);
        let project = root.join(REPO_HOOKS_DIR);
        let native = fixture.base.join("git-hooks");
        for dir in [
            hook_dir(&local, "pre-push"),
            hook_dir(&project, "pre-push"),
            root.join(".husky"),
            root.join(".git-hooks"),
            native.clone(),
        ] {
            fs::create_dir_all(dir).unwrap();
        }
        fixture.script(&hook_dir(&local, "pre-push"), "00-local.sh", "local");
        fixture.script(&hook_dir(&project, "pre-push"), "00-project.sh", "project");
        fixture.script(&root.join(".husky"), "pre-push", "husky");
        fixture.script(&root.join(".git-hooks"), "pre-push", "git-hooks");
        fixture.script(&native, "pre-push", "native");
        fixture.paths.local = Some(local);
        fixture.paths.project = Some(project);
        fixture.paths.root = Some(root);
        fixture.paths.native_hooks = Some(native);

        let result = run(
            &fixture.paths,
            "pre-push",
            &[],
            &crate::common::test_app("runner"),
        );

        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            fixture.output(),
            "global:\nlocal:\nproject:\nhusky:\ngit-hooks:\nnative:\n"
        );
    }
}
