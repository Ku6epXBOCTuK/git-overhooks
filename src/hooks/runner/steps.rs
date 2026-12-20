use std::{
    env::current_exe,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use crate::{
    common::AppPaths,
    error::AppError,
    hooks::{
        self, Builtin, HooksConfig,
        sources::{HookPaths, HookSource},
    },
};

pub(super) struct Shell {
    pub(super) sh: PathBuf,
    pub(super) goh_bin: PathBuf,
}

pub(super) struct RepoContext {
    pub(super) root: PathBuf,
    pub(super) config: HooksConfig,
    pub(super) key: String,
    pub(super) path: String,
}

pub(super) enum Step {
    Builtin {
        builtin: Builtin,
        repo: Arc<RepoContext>,
    },
    Script {
        path: PathBuf,
        shell: Arc<Shell>,
    },
}

enum Pending {
    Builtin { builtin: Builtin, root: PathBuf },
    Script(PathBuf),
}

#[derive(Default)]
struct Resources {
    repo: Option<Arc<RepoContext>>,
    shell: Option<Arc<Shell>>,
}

impl Resources {
    fn repo(&mut self, root: &Path, app: &AppPaths) -> Result<Arc<RepoContext>, AppError> {
        if let Some(repo) = &self.repo {
            return Ok(Arc::clone(repo));
        }

        let repo = Arc::new(repo_context(root, app)?);
        self.repo = Some(Arc::clone(&repo));
        Ok(repo)
    }

    fn shell(&mut self) -> Result<Arc<Shell>, AppError> {
        if let Some(shell) = &self.shell {
            return Ok(Arc::clone(shell));
        }

        let shell = Arc::new(Shell {
            sh: resolve_sh()?,
            goh_bin: current_exe()?,
        });
        self.shell = Some(Arc::clone(&shell));
        Ok(shell)
    }
}

fn repo_context(root: &Path, app: &AppPaths) -> Result<RepoContext, AppError> {
    Ok(RepoContext {
        root: root.to_path_buf(),
        config: HooksConfig::load_repo(root, app)?,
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
fn merge_dir(
    builtins: impl IntoIterator<Item = (Builtin, PathBuf)>,
    scripts: impl IntoIterator<Item = PathBuf>,
) -> Vec<Pending> {
    let mut named: Vec<(String, Pending)> = builtins
        .into_iter()
        .map(|(builtin, root)| {
            (
                builtin.script_name().to_string(),
                Pending::Builtin { builtin, root },
            )
        })
        .collect();

    for path in scripts {
        let name = file_name(&path);

        if Builtin::from_script(&name).is_some() {
            continue;
        }

        named.push((name, Pending::Script(path)));
    }

    named.sort_by(|a, b| a.0.cmp(&b.0));
    named.into_iter().map(|(_, pending)| pending).collect()
}

fn materialize(
    pending: Pending,
    resources: &mut Resources,
    app: &AppPaths,
) -> Result<Step, AppError> {
    match pending {
        Pending::Builtin { builtin, root } => Ok(Step::Builtin {
            builtin,
            repo: resources.repo(&root, app)?,
        }),
        Pending::Script(path) => Ok(Step::Script {
            path,
            shell: resources.shell()?,
        }),
    }
}

pub(super) fn collect_steps(
    paths: &HookPaths,
    hook: &str,
    app: &AppPaths,
) -> Result<Vec<Step>, AppError> {
    let mut resources = Resources::default();
    let mut steps = Vec::new();

    for source in paths.sources(hook) {
        match source {
            HookSource::GlobalDir(dir) => {
                let builtins = paths.root.as_deref().into_iter().flat_map(|root| {
                    Builtin::ALL
                        .into_iter()
                        .filter(|builtin| builtin.hook_name() == hook)
                        .map(move |builtin| (builtin, root.to_path_buf()))
                });

                for pending in merge_dir(builtins, list_sorted_files(&dir)) {
                    steps.push(materialize(pending, &mut resources, app)?);
                }
            }
            HookSource::Dir(dir) => {
                for path in list_sorted_files(&dir) {
                    steps.push(materialize(Pending::Script(path), &mut resources, app)?);
                }
            }
            HookSource::File(path) => {
                steps.push(materialize(Pending::Script(path), &mut resources, app)?);
            }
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
