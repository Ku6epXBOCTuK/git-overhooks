use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use crate::error::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SourceOrigin {
    Index,
    Worktree,
}

fn command(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command.args(args).current_dir(root);
    command
}

pub fn git_error(command: &str, detail: impl Into<String>) -> Error {
    Error::GitFailed {
        command: command.to_string(),
        detail: detail.into(),
    }
}

fn git_command(args: &[&str]) -> String {
    format!("git {}", args.join(" "))
}

#[must_use]
pub fn git_failed(args: &[&str], status: ExitStatus, stderr: &[u8]) -> Error {
    let code = status.code().unwrap_or(-1);
    let stderr = String::from_utf8_lossy(stderr);
    let detail = stderr.trim();
    let detail = if detail.is_empty() {
        format!("exit code {code}")
    } else {
        format!("exit code {code}: {detail}")
    };
    git_error(&git_command(args), detail)
}

/// # Errors
/// Returns [`Error`] when git cannot run or exits with a failure.
pub fn git(root: &Path, args: &[&str]) -> Result<Vec<String>, Error> {
    let output = command(root, args)
        .output()
        .map_err(|err| git_error(&git_command(args), err.to_string()))?;

    if !output.status.success() {
        return Err(git_failed(args, output.status, &output.stderr));
    }

    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

/// # Errors
/// Returns [`Error`] when git cannot run or exits with a failure.
pub fn git_z(root: &Path, args: &[&str]) -> Result<Vec<String>, Error> {
    let output = command(root, args)
        .output()
        .map_err(|err| git_error(&git_command(args), err.to_string()))?;

    if !output.status.success() {
        return Err(git_failed(args, output.status, &output.stderr));
    }

    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect())
}

/// # Errors
/// Returns [`Error`] when git cannot run or exits with a failure.
pub fn git_config(root: &Path, key: &str) -> Result<Option<String>, Error> {
    let args = ["config", "--get", key];
    let output = command(root, &args)
        .output()
        .map_err(|err| git_error(&git_command(&args), err.to_string()))?;

    match output.status.code() {
        Some(0) => {
            let value = String::from_utf8_lossy(&output.stdout);
            let value = value.trim();

            if value.is_empty() {
                Ok(None)
            } else {
                Ok(Some(value.to_string()))
            }
        }
        Some(1) => Ok(None),
        _ => Err(git_failed(&args, output.status, &output.stderr)),
    }
}

/// # Errors
/// Returns [`Error`] when git cannot run or exits with a failure.
pub fn git_bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>, Error> {
    let output = command(root, args)
        .output()
        .map_err(|err| git_error(&git_command(args), err.to_string()))?;

    if !output.status.success() {
        return Err(git_failed(args, output.status, &output.stderr));
    }

    Ok(output.stdout)
}

/// # Errors
/// Returns [`Error`] when git cannot run, write input or exits with a failure.
pub fn git_stdin(root: &Path, args: &[&str], input: &[u8]) -> Result<Vec<u8>, Error> {
    let command = format!("git {}", args.join(" "));
    let mut child = Command::new("git")
        .args(args)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| git_error(&command, err.to_string()))?;

    {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| git_error(&command, "stdin is not piped"))?;
        stdin
            .write_all(input)
            .map_err(|err| git_error(&command, err.to_string()))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|err| git_error(&command, err.to_string()))?;

    if !output.status.success() {
        return Err(git_failed(args, output.status, &output.stderr));
    }

    Ok(output.stdout)
}

/// # Errors
/// Returns [`Error`] when git cannot be started.
pub fn git_status(root: &Path, args: &[&str]) -> Result<ExitStatus, Error> {
    command(root, args)
        .status()
        .map_err(|err| git_error(&git_command(args), err.to_string()))
}

/// # Errors
/// Returns [`Error`] when git cannot list repository files.
pub fn collect_files(root: &Path, origin: SourceOrigin) -> Result<Vec<String>, Error> {
    let mut set = BTreeSet::new();

    for file in git_z(
        root,
        &[
            "diff",
            "--cached",
            "--name-only",
            "--diff-filter=ACMR",
            "-z",
        ],
    )? {
        set.insert(file);
    }

    if origin == SourceOrigin::Index {
        return Ok(set.into_iter().collect());
    }

    for file in git_z(root, &["ls-files", "-z", "--modified"])? {
        set.insert(file);
    }

    for file in git_z(root, &["ls-files", "-z", "--others", "--exclude-standard"])? {
        set.insert(file);
    }

    Ok(set.into_iter().collect())
}

/// # Errors
/// Returns [`Error`] when the current directory is not a git repository.
pub fn repo_root() -> Result<PathBuf, Error> {
    let args = ["rev-parse", "--show-toplevel"];
    let output = Command::new("git")
        .args(args)
        .output()
        .map_err(|err| git_error(&git_command(&args), err.to_string()))?;

    if !output.status.success() {
        return Err(git_failed(&args, output.status, &output.stderr));
    }

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();

    if text.is_empty() {
        return Err(git_error(&git_command(&args), "empty output"));
    }

    Ok(PathBuf::from(text))
}

/// # Errors
/// Returns [`Error`] when git cannot resolve the repository directory.
pub fn absolute_git_dir(root: &Path) -> Result<PathBuf, Error> {
    let args = ["rev-parse", "--absolute-git-dir"];
    git(root, &args)?
        .into_iter()
        .next()
        .map(PathBuf::from)
        .ok_or_else(|| git_error(&git_command(&args), "empty output"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RepoPaths {
    pub root: PathBuf,
    pub git_dir: PathBuf,
}

impl RepoPaths {
    #[must_use]
    pub fn new(root: PathBuf, git_dir: PathBuf) -> Self {
        Self { root, git_dir }
    }

    /// # Errors
    /// Returns [`Error::NotAGitRepository`] outside a git repository.
    pub fn discover() -> Result<Self, Error> {
        Self::discover_optional()?.ok_or(Error::NotAGitRepository)
    }

    /// # Errors
    /// Returns [`Error`] when git cannot inspect the repository.
    pub fn discover_optional() -> Result<Option<Self>, Error> {
        let Ok(root) = repo_root() else {
            return Ok(None);
        };
        let git_dir = absolute_git_dir(&root)?;

        Ok(Some(Self { root, git_dir }))
    }
}

/// # Errors
/// Returns [`Error`] when git cannot read the staged file content.
pub fn read_staged_bytes(root: &Path, file: &str) -> Result<Vec<u8>, Error> {
    git_bytes(root, &["show", &format!(":{file}")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_failure_reports_command_and_stderr() {
        let root = std::env::temp_dir().join(format!("goh-git-error-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(&root)
            .status()
            .unwrap();

        let err = git(&root, &["diff", "--no-such-option"]).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("git diff --no-such-option"), "{text}");
        assert!(text.contains("invalid option"), "{text}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_read_failure_reports_command_and_stderr() {
        let root = std::env::temp_dir().join(format!("goh-git-staged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q"]).unwrap();

        let err = read_staged_bytes(&root, "missing.rs").unwrap_err();
        let text = err.to_string();
        assert!(text.contains("git show :missing.rs"), "{text}");
        assert!(text.contains("exit code"), "{text}");
        assert!(text.contains("does not exist"), "{text}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn git_z_keeps_non_ascii_paths_unquoted() {
        let root = std::env::temp_dir().join(format!("goh-git-z-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        for args in [
            &["init", "-q"][..],
            &["config", "user.email", "test@example.com"],
            &["config", "user.name", "Test"],
        ] {
            let status = Command::new("git")
                .args(args)
                .current_dir(&root)
                .status()
                .unwrap();
            assert!(status.success(), "{args:?}");
        }

        std::fs::write(root.join("файл.txt"), "x\n").unwrap();
        let status = Command::new("git")
            .args(["add", "файл.txt"])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(status.success());

        let files = git_z(&root, &["ls-files", "-z"]).unwrap();
        assert_eq!(files, vec!["файл.txt".to_string()]);

        let _ = std::fs::remove_dir_all(&root);
    }
}
