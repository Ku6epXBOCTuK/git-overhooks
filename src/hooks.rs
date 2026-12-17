use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::{common::AppPaths, config::read_file, error::AppError, git_util};

pub(crate) mod runner;
pub(crate) mod sources;

pub(crate) const WILDCARD: &str = "*";

macro_rules! checks {
    ($($variant:ident {
        name: $name:literal,
        script: $script:literal,
        hook: $hook:literal,
        description: $description:literal,
        run: $run:path,
    }),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Check {
            $( $variant ),+
        }

        impl Check {
            pub(crate) const COUNT: usize = [$( stringify!($variant) ),+].len();
            #[cfg(test)]
            pub(crate) const ALL: [Self; Self::COUNT] = [$( Self::$variant ),+];

            pub(crate) const fn name(self) -> &'static str {
                match self {
                    $( Self::$variant => $name ),+
                }
            }

            pub(crate) const fn script_name(self) -> &'static str {
                match self {
                    $( Self::$variant => $script ),+
                }
            }

            pub(crate) const fn hook_name(self) -> &'static str {
                match self {
                    $( Self::$variant => $hook ),+
                }
            }

            pub(crate) const fn description(self) -> &'static str {
                match self {
                    $( Self::$variant => $description ),+
                }
            }

            pub(crate) fn run(
                self,
                root: &Path,
                app: &AppPaths,
            ) -> Result<(), AppError> {
                match self {
                    $( Self::$variant => $run(root, app) ),+
                }
            }
        }
    };
}

checks! {
    Format {
        name: "format",
        script: "00-format.sh",
        hook: "pre-commit",
        description: "the formatter",
        run: crate::format::hook,
    },
    Comments {
        name: "comments",
        script: "01-comments.sh",
        hook: "pre-commit",
        description: "comment rules",
        run: crate::comments::hook,
    },
    Ascii {
        name: "ascii",
        script: "02-ascii.sh",
        hook: "pre-commit",
        description: "ascii test names and messages",
        run: crate::ascii::hook,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Tasks,
}

impl Action {
    pub(crate) const COUNT: usize = 1;
    #[cfg(test)]
    pub(crate) const ALL: [Self; Self::COUNT] = [Self::Tasks];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Tasks => "tasks",
        }
    }

    pub(crate) const fn script_name(self) -> &'static str {
        match self {
            Self::Tasks => "03-tasks.sh",
        }
    }

    pub(crate) const fn hook_name(self) -> &'static str {
        match self {
            Self::Tasks => "post-commit",
        }
    }

    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::Tasks => "close tracker tasks from commit messages",
        }
    }

    pub(crate) fn run(self, root: &Path, app: &AppPaths) -> Result<(), AppError> {
        match self {
            Self::Tasks => crate::tracker::run(root, app),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Builtin {
    Check(Check),
    Action(Action),
}

impl Builtin {
    pub(crate) const ALL: [Self; Check::COUNT + Action::COUNT] = [
        Self::Check(Check::Format),
        Self::Check(Check::Comments),
        Self::Check(Check::Ascii),
        Self::Action(Action::Tasks),
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Check(check) => check.name(),
            Self::Action(action) => action.name(),
        }
    }

    pub(crate) const fn script_name(self) -> &'static str {
        match self {
            Self::Check(check) => check.script_name(),
            Self::Action(action) => action.script_name(),
        }
    }

    pub(crate) const fn hook_name(self) -> &'static str {
        match self {
            Self::Check(check) => check.hook_name(),
            Self::Action(action) => action.hook_name(),
        }
    }

    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::Check(check) => check.description(),
            Self::Action(action) => action.description(),
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|builtin| builtin.name() == name.as_str())
    }

    pub(crate) fn from_script(file_name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|builtin| builtin.script_name() == file_name)
    }
}

impl From<Check> for Builtin {
    fn from(check: Check) -> Self {
        Self::Check(check)
    }
}

impl From<Action> for Builtin {
    fn from(action: Action) -> Self {
        Self::Action(action)
    }
}

pub(crate) fn expected() -> String {
    Builtin::ALL
        .iter()
        .map(|builtin| builtin.name())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn expected_with_wildcard() -> String {
    format!("{} or {}", expected(), WILDCARD)
}

pub(crate) fn help_rows() -> String {
    let width = Builtin::ALL
        .iter()
        .map(|builtin| builtin.name().len())
        .max()
        .unwrap_or(0)
        + 2;

    Builtin::ALL
        .iter()
        .map(|builtin| {
            format!(
                "  {:<width$}{}, {}, {}",
                builtin.name(),
                builtin.description(),
                builtin.hook_name(),
                builtin.script_name()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HooksFile {
    #[serde(default)]
    disabled: Option<Vec<String>>,
    #[serde(default)]
    repos: Option<BTreeMap<String, Vec<String>>>,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct HooksConfig {
    disabled: Vec<String>,
    repos: BTreeMap<String, Vec<String>>,
}

impl HooksConfig {
    pub(crate) fn load(global: Option<&Path>, project: Option<&Path>) -> Result<Self, AppError> {
        let mut config = Self::default();

        for path in [global, project].into_iter().flatten() {
            if let Some(file) = read_file(path)?
                && let Some(hooks) = file.hooks
            {
                config.apply(hooks, path)?;
            }
        }

        Ok(config)
    }

    pub(crate) fn load_repo(root: &Path, app: &AppPaths) -> Result<Self, AppError> {
        let global = app.dir().join(crate::common::CONFIG_FILE);
        let project = root.join(crate::common::CONFIG_FILE);
        Self::load(Some(&global), Some(&project))
    }

    /// NOTE: the project file wins over the global one per setting: a project
    /// can bring a check back that the global config disables everywhere.
    fn apply(&mut self, file: HooksFile, path: &Path) -> Result<(), AppError> {
        if let Some(disabled) = file.disabled {
            self.disabled = validate(disabled, "hooks.disabled", path)?;
        }

        if let Some(repos) = file.repos {
            for (key, checks) in repos {
                let checks = validate(checks, "hooks.repos", path)?;
                self.repos.insert(key, checks);
            }
        }

        Ok(())
    }

    pub(crate) fn is_disabled(&self, repo: &str, path: &str, builtin: Builtin) -> bool {
        if hits(&self.disabled, builtin) {
            return true;
        }

        self.repos.iter().any(|(pattern, checks)| {
            (crate::ignore::glob_match(pattern, repo) || crate::ignore::glob_match(pattern, path))
                && hits(checks, builtin)
        })
    }
}

fn hits(checks: &[String], builtin: Builtin) -> bool {
    checks
        .iter()
        .any(|item| item == WILDCARD || Builtin::parse(item) == Some(builtin))
}

fn validate(checks: Vec<String>, section: &str, path: &Path) -> Result<Vec<String>, AppError> {
    for item in &checks {
        if item != WILDCARD && Builtin::parse(item).is_none() {
            return Err(AppError::Config {
                path: path.display().to_string(),
                message: format!(
                    "unknown built-in {item:?} in {section}: expected {}",
                    expected_with_wildcard()
                ),
            });
        }
    }

    Ok(checks)
}

pub(crate) fn repo_key(root: &Path) -> String {
    let remote = git_util::git_config(root, "remote.origin.url")
        .ok()
        .flatten();

    remote
        .as_deref()
        .and_then(normalize_remote)
        .unwrap_or_else(|| path_key(root))
}

pub(crate) fn normalize_key(raw: &str) -> String {
    let raw = raw.trim();
    normalize_remote(raw).unwrap_or_else(|| {
        let path = Path::new(raw);
        if raw.contains('/') || raw.contains('\\') {
            path_key(path)
        } else {
            raw.trim_end_matches('/').to_string()
        }
    })
}

/// NOTE: the key is host/owner/name for a remote and an absolute path for a
/// repository without one, so a rule matches the same clone after a move only
/// when the remote is set.
fn normalize_remote(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_end_matches('/');
    let raw = raw.strip_suffix(".git").unwrap_or(raw);

    if !raw.contains("://") {
        let (host, path) = raw.split_once(':')?;
        if !host.contains('@') {
            return None;
        }
        let host = host.rsplit('@').next().unwrap_or(host);
        return join_key(host, path);
    }

    let (scheme, rest) = raw.split_once("://")?;
    if scheme.eq_ignore_ascii_case("file") {
        return None;
    }

    let (authority, path) = rest.split_once('/')?;
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = host.split(':').next().unwrap_or(host);
    join_key(host, path)
}

fn join_key(host: &str, path: &str) -> Option<String> {
    let path = path.trim_matches('/');
    if host.is_empty() || path.is_empty() {
        return None;
    }
    Some(format!("{}/{}", host.to_ascii_lowercase(), path))
}

pub(crate) fn path_key(path: &Path) -> String {
    dunce::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

/// NOTE: the key covers everything below the folder, not the folder itself:
/// a repository rooted exactly there is ignored by its own key instead.
pub(crate) fn folder_key(path: &Path) -> Result<String, AppError> {
    let path = dunce::canonicalize(path)
        .map_err(|_| AppError::InvalidArgument(format!("folder not found: {}", path.display())))?;
    let path = path.to_string_lossy().replace('\\', "/");
    let path = path.trim_end_matches('/');

    Ok(format!("{path}/{WILDCARD}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(dir: &str, text: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(dir);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(crate::common::CONFIG_FILE);
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn remote_forms_become_host_slash_path() {
        assert_eq!(
            normalize_remote("git@github.com:acme/tool.git").as_deref(),
            Some("github.com/acme/tool")
        );
        assert_eq!(
            normalize_remote("https://github.com/acme/tool.git").as_deref(),
            Some("github.com/acme/tool")
        );
        assert_eq!(
            normalize_remote("ssh://git@github.com:22/acme/tool").as_deref(),
            Some("github.com/acme/tool")
        );
        assert_eq!(
            normalize_remote("https://GitHub.com/Acme/Tool/").as_deref(),
            Some("github.com/Acme/Tool")
        );
    }

    #[test]
    fn local_remote_is_not_a_key() {
        assert!(normalize_remote("C:/repos/tool").is_none());
        assert!(normalize_remote("/home/me/tool").is_none());
        assert!(normalize_remote("file:///c:/repos/tool").is_none());
        assert!(normalize_remote("../tool").is_none());
    }

    #[test]
    fn repo_key_falls_back_to_path() {
        let root = std::env::temp_dir().join(format!("goh-repo-key-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let key = repo_key(&root);
        assert!(key.contains("goh-repo-key"), "{key}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn builtin_names_round_trip() {
        assert_eq!(Builtin::parse("ascii"), Some(Builtin::Check(Check::Ascii)));
        assert_eq!(
            Builtin::parse("Format"),
            Some(Builtin::Check(Check::Format))
        );
        assert_eq!(
            Builtin::parse("tasks"),
            Some(Builtin::Action(Action::Tasks))
        );
        assert_eq!(Builtin::parse("lint"), None);
        assert_eq!(
            Builtin::from_script("01-comments.sh"),
            Some(Builtin::Check(Check::Comments))
        );
        assert_eq!(
            Builtin::from_script("03-tasks.sh"),
            Some(Builtin::Action(Action::Tasks))
        );
        assert_eq!(Builtin::from_script("publish.sh"), None);
    }

    #[test]
    fn builtin_names_cover_every_check_and_action() {
        for check in Check::ALL {
            assert_eq!(check.hook_name(), "pre-commit");
            assert_eq!(
                Builtin::from_script(check.script_name()),
                Some(Builtin::Check(check))
            );
        }
        for action in Action::ALL {
            assert_eq!(action.hook_name(), "post-commit");
            assert_eq!(
                Builtin::from_script(action.script_name()),
                Some(Builtin::Action(action))
            );
        }
        let names: Vec<&str> = Builtin::ALL.into_iter().map(Builtin::name).collect();
        for name in ["format", "comments", "ascii", "tasks"] {
            assert!(names.contains(&name), "{name}");
        }
    }

    #[test]
    fn generated_text_mentions_every_builtin() {
        let names = expected();
        let wildcard = expected_with_wildcard();
        let rows = help_rows();

        for builtin in Builtin::ALL {
            assert!(names.contains(builtin.name()), "{}", builtin.name());
            assert!(wildcard.contains(builtin.name()), "{}", builtin.name());
            assert!(rows.contains(builtin.name()), "{}", builtin.name());
            assert!(
                rows.contains(builtin.description()),
                "{}",
                builtin.description()
            );
            assert!(
                rows.contains(builtin.script_name()),
                "{}",
                builtin.script_name()
            );
            assert!(
                rows.contains(builtin.hook_name()),
                "{}",
                builtin.hook_name()
            );
        }
    }

    #[test]
    fn table_order_matches_script_order() {
        let scripts: Vec<&str> = Builtin::ALL
            .iter()
            .map(|builtin| builtin.script_name())
            .collect();
        let mut sorted = scripts.clone();
        sorted.sort_unstable();

        assert_eq!(scripts, sorted);
    }

    #[test]
    fn repo_glob_disables_matching_check() {
        let path = write(
            "goh-hooks-test-1",
            "[hooks.repos]\n\"github.com/acme/*\" = [\"format\"]\n",
        );
        let config = HooksConfig::load(Some(&path), None).unwrap();

        assert!(config.is_disabled(
            "github.com/acme/tool",
            "C:/repos/tool",
            Check::Format.into()
        ));
        assert!(!config.is_disabled(
            "github.com/acme/tool",
            "C:/repos/tool",
            Check::Comments.into()
        ));
        assert!(!config.is_disabled(
            "github.com/other/tool",
            "C:/repos/tool",
            Check::Format.into()
        ));
    }

    #[test]
    fn wildcard_disables_every_builtin() {
        let path = write(
            "goh-hooks-test-2",
            "[hooks.repos]\n\"github.com/acme/tool\" = [\"*\"]\n",
        );
        let config = HooksConfig::load(Some(&path), None).unwrap();

        for builtin in Builtin::ALL {
            assert!(config.is_disabled("github.com/acme/tool", "C:/repos/tool", builtin));
        }
    }

    #[test]
    fn project_file_overrides_global_disabled() {
        let global = write("goh-hooks-test-3", "[hooks]\ndisabled = [\"format\"]\n");
        let project = write("goh-hooks-test-4", "[hooks]\ndisabled = []\n");
        let config = HooksConfig::load(Some(&global), Some(&project)).unwrap();

        assert!(!config.is_disabled(
            "github.com/acme/tool",
            "C:/repos/tool",
            Check::Format.into()
        ));
    }

    #[test]
    fn project_repos_add_to_global_ones() {
        let global = write(
            "goh-hooks-test-5",
            "[hooks.repos]\n\"github.com/acme/*\" = [\"format\"]\n",
        );
        let project = write(
            "goh-hooks-test-6",
            "[hooks.repos]\n\"github.com/other/tool\" = [\"comments\"]\n",
        );
        let config = HooksConfig::load(Some(&global), Some(&project)).unwrap();

        assert!(config.is_disabled(
            "github.com/acme/tool",
            "C:/repos/tool",
            Check::Format.into()
        ));
        assert!(config.is_disabled(
            "github.com/other/tool",
            "C:/repos/tool",
            Check::Comments.into()
        ));
    }

    #[test]
    fn unknown_check_is_an_error() {
        let path = write("goh-hooks-test-7", "[hooks]\ndisabled = [\"lint\"]\n");
        let err = HooksConfig::load(Some(&path), None).unwrap_err();
        assert!(err.to_string().contains("lint"), "{err}");
        assert!(err.to_string().contains(&expected_with_wildcard()), "{err}");
    }

    #[test]
    fn path_key_normalizes_separators() {
        let key = normalize_key("C:\\repos\\tool\\");
        assert!(!key.contains('\\'), "{key}");
        assert!(key.ends_with("tool"), "{key}");
    }

    #[test]
    fn folder_rule_matches_a_repo_with_a_remote() {
        let path = write(
            "goh-hooks-test-8",
            "[hooks.repos]\n\"C:/work/*\" = [\"format\"]\n",
        );
        let config = HooksConfig::load(Some(&path), None).unwrap();

        assert!(config.is_disabled(
            "github.com/acme/tool",
            "C:/work/group/tool",
            Check::Format.into()
        ));
        assert!(!config.is_disabled(
            "github.com/acme/tool",
            "C:/workshop/tool",
            Check::Format.into()
        ));
        assert!(!config.is_disabled(
            "github.com/acme/tool",
            "C:/work/group/tool",
            Check::Comments.into()
        ));
    }

    #[test]
    fn folder_key_is_a_recursive_prefix() {
        let dir = std::env::temp_dir().join(format!("goh-folder-key-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let key = folder_key(&dir).unwrap();
        assert!(key.ends_with("/*"), "{key}");
        assert!(!key.contains('\\'), "{key}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_key_rejects_a_missing_folder() {
        let dir = std::env::temp_dir().join(format!("goh-folder-missing-{}", std::process::id()));
        let err = folder_key(&dir).unwrap_err();
        assert!(err.to_string().contains("not found"), "{err}");
    }
}
