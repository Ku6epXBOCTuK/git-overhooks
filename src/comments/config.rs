use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::{error::AppError, hooks::HooksFile, hooks_path::HooksPathFile, syntax::Language};

use super::doc::PlainDocs;

pub(crate) use crate::common::{CONFIG_FILE, IGNORE_FILE};

pub(crate) const DEFAULT_CONFIG: &str = r#"[comments]
max_lines = 3

# NOTE: plain documentation blocks are accepted only in these paths; empty
# means "only documentation with a signal".
doc_paths = []

# NOTE: extra comment directives for tools in this project. The built-in list
# always applies; @-prefixed annotations are skipped without being listed.
directives = []

# NOTE: key is the canonical spelling, values are punctuation variants.
# A table value scopes the keyword to one language: SAFETY = { language = "rust" }.
# Case is normalized automatically, so list only the dashes you accept.
[comments.keywords]
NOTE = []
TODO = ["to-do"]
FIXME = ["fix-me"]
SAFETY = { language = "rust" }
"#;

pub(crate) const DEFAULT_IGNORE: &str = r#"# Global ignore patterns for goh.
# One pattern per line, same syntax as .gitignore.
# A line starting with "!" cancels an ignore: "!coverage" checks that folder.
#
# These are the default exclusions for dependencies, build output and caches.
# Delete a line to check that folder, add a line to exclude another one.
#
# NOTE: version control databases (.git, .svn, .hg, .bzr) and OS leftovers
# (.DS_Store, Thumbs.db, $RECYCLE.BIN) are ignored by goh itself and cannot be
# re-enabled.

# Dependencies
node_modules
.yarn
.pnp
bower_components
.venv
venv
vendor

# Build output
dist
target
.next
.nuxt
.output
.svelte-kit
.angular
.astro
.docusaurus
.turbo
.serverless
obj

# Caches and reports
.cache
.eslintcache
.tsbuildinfo
.pytest_cache
.mypy_cache
.ruff_cache
__pycache__
.rcache
.nyc_output
coverage
.gradle
.parcel-cache
.vite
.expo
.terraform
"#;

/// NOTE: lookup ignores case only; punctuation must be listed as an alias,
/// so `to-do` is accepted while `to.do` is not.
fn fold(word: &str) -> String {
    word.to_ascii_lowercase()
}

pub(crate) const DEFAULT_DIRECTIVES: &[&str] = &[
    "!",
    "#__PURE__",
    "@__PURE__",
    "@vite-ignore",
    "bandit:",
    "biome-ignore",
    "c8 ignore",
    "checkstyle:",
    "code:",
    "deno-coverage-",
    "deno-fmt-",
    "deno-lint-ignore",
    "endregion",
    "eslint-",
    "flake8:",
    "fmt:",
    "go:",
    "istanbul",
    "isort:",
    "jshint",
    "jslint",
    "noinspection",
    "nolint",
    "nopmd",
    "nosec",
    "nosonar",
    "node:coverage",
    "noqa",
    "phpcs:",
    "prettier-ignore",
    "pragma:",
    "psalm-suppress",
    "pyright:",
    "pylint:",
    "region",
    "revive:",
    "ruff:",
    "shellcheck",
    "stylelint",
    "suppress",
    "swiftlint:",
    "tflint-ignore",
    "ts-ignore",
    "tslint:",
    "type:",
    "vim:",
    "vscode:",
    "webpack",
];

#[derive(Debug, Clone)]
pub(crate) struct Directives {
    prefixes: Vec<String>,
}

impl Default for Directives {
    fn default() -> Self {
        Self {
            prefixes: DEFAULT_DIRECTIVES
                .iter()
                .map(|prefix| fold(prefix))
                .collect(),
        }
    }
}

impl Directives {
    pub(crate) fn extend(&mut self, extra: Vec<String>) {
        self.prefixes.extend(
            extra
                .into_iter()
                .map(|prefix| fold(prefix.trim()))
                .filter(|prefix| !prefix.is_empty()),
        );
    }

    pub(crate) fn matches(&self, content: &str) -> bool {
        let folded = prepared(content);
        self.has_prefix(&folded) || is_at_directive(&folded)
    }

    /// NOTE: a `JSDoc` tag is documentation syntax, not a tool pragma, so the
    /// `@`-rule is off inside `/* */` blocks where detached tags stay detectable.
    pub(crate) fn matches_block(&self, content: &str) -> bool {
        let folded = prepared(content);
        self.has_prefix(&folded)
    }

    fn has_prefix(&self, folded: &str) -> bool {
        self.prefixes
            .iter()
            .any(|prefix| folded.starts_with(prefix))
    }
}

fn prepared(content: &str) -> String {
    let content = content.trim_start_matches([' ', '\t', ':', '-', '*']);
    fold(content)
}

fn is_at_directive(folded: &str) -> bool {
    let mut chars = folded.chars();
    matches!(chars.next(), Some('@'))
        && matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[derive(Debug, Clone)]
pub(crate) struct Keyword {
    pub(crate) canonical: String,
    pub(crate) aliases: Vec<String>,
    pub(crate) language: Option<Language>,
}

impl Keyword {
    pub(crate) fn new(name: &str, aliases: Vec<String>) -> Self {
        Self {
            canonical: name.to_ascii_uppercase(),
            aliases,
            language: None,
        }
    }

    pub(crate) fn in_language(name: &str, aliases: Vec<String>, language: Language) -> Self {
        Self {
            canonical: name.to_ascii_uppercase(),
            aliases,
            language: Some(language),
        }
    }

    pub(crate) fn matches(&self, folded: &str, language: Language) -> bool {
        if self.language.is_some_and(|only| only != language) {
            return false;
        }
        fold(&self.canonical) == folded || self.aliases.iter().any(|alias| fold(alias) == folded)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CommentConfig {
    pub(crate) keywords: Vec<Keyword>,
    pub(crate) max_lines: usize,
    pub(crate) doc_paths: Vec<String>,
    pub(crate) directives: Directives,
}

impl Default for CommentConfig {
    fn default() -> Self {
        Self {
            keywords: vec![
                Keyword::new("NOTE", Vec::new()),
                Keyword::new("TODO", vec!["to-do".to_string()]),
                Keyword::new("FIXME", vec!["fix-me".to_string()]),
                Keyword::in_language("SAFETY", Vec::new(), Language::Rust),
            ],
            max_lines: 3,
            doc_paths: Vec::new(),
            directives: Directives::default(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileConfig {
    comments: Option<CommentsFile>,
    pub(crate) hooks: Option<HooksFile>,
    pub(crate) hooks_path: Option<HooksPathFile>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CommentsFile {
    max_lines: Option<usize>,
    keywords: Option<BTreeMap<String, KeywordSpec>>,
    doc_paths: Option<Vec<String>>,
    directives: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum KeywordSpec {
    Aliases(Vec<String>),
    Scoped(ScopedKeyword),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopedKeyword {
    language: String,
    #[serde(default)]
    aliases: Vec<String>,
}

impl KeywordSpec {
    fn into_keyword(self, name: &str) -> Result<Keyword, String> {
        match self {
            Self::Aliases(aliases) => Ok(Keyword::new(name, aliases)),
            Self::Scoped(spec) => {
                let language = Language::from_config_name(&spec.language).ok_or_else(|| {
                    format!(
                        "unknown language {:?} for keyword {name}: expected \"rust\"",
                        spec.language
                    )
                })?;
                Ok(Keyword::in_language(name, spec.aliases, language))
            }
        }
    }
}

/// NOTE: doc paths follow the .gohignore shape: a trailing `/**` and a
/// trailing slash are dropped, so a directory matches every file below it.
fn doc_pattern(raw: &str) -> &str {
    let pattern = raw.trim().trim_start_matches("./").trim_end_matches('/');
    pattern
        .strip_suffix("/**")
        .unwrap_or(pattern)
        .trim_end_matches('/')
}

impl CommentConfig {
    pub(crate) fn plain_doc_for(&self, file: &str) -> PlainDocs {
        let file = file.replace('\\', "/");
        let file = file.trim_start_matches("./");

        let allowed = self.doc_paths.iter().any(|raw| {
            let pattern = doc_pattern(raw);
            !pattern.is_empty() && crate::ignore::pattern_matches_path(pattern, file)
        });
        if allowed {
            PlainDocs::Allowed
        } else {
            PlainDocs::Forbidden
        }
    }

    pub(crate) fn canonical_keyword(&self, word: &str, language: Language) -> Option<String> {
        let folded = fold(word);
        if folded.is_empty() {
            return None;
        }
        self.keywords
            .iter()
            .find(|keyword| keyword.matches(&folded, language))
            .map(|keyword| keyword.canonical.clone())
    }

    /// NOTE: the project file overrides the global one per setting, so a
    /// project can change `max_lines` and keep the global keyword table.
    pub(crate) fn load(
        global_path: Option<&Path>,
        project_path: Option<&Path>,
    ) -> Result<Self, AppError> {
        let mut config = Self::default();

        for path in [global_path, project_path].into_iter().flatten() {
            if let Some(file) = read_file(path)? {
                config.apply(file).map_err(|message| AppError::Config {
                    path: path.display().to_string(),
                    message,
                })?;
            }
        }

        Ok(config)
    }

    fn apply(&mut self, file: FileConfig) -> Result<(), String> {
        let Some(comments) = file.comments else {
            return Ok(());
        };

        if let Some(max_lines) = comments.max_lines {
            self.max_lines = max_lines.clamp(1, 100);
        }

        if let Some(keywords) = comments.keywords
            && !keywords.is_empty()
        {
            self.keywords = keywords
                .into_iter()
                .map(|(name, spec)| spec.into_keyword(&name))
                .collect::<Result<_, _>>()?;
        }

        if let Some(doc_paths) = comments.doc_paths {
            self.doc_paths = doc_paths;
        }

        if let Some(directives) = comments.directives {
            self.directives.extend(directives);
        }

        Ok(())
    }
}

pub(crate) fn read_file(path: &Path) -> Result<Option<FileConfig>, AppError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };

    // NOTE: an unknown key or a broken file is a mistake in the config, so the
    // run stops instead of silently checking files with the defaults.
    let file: FileConfig = toml::from_str(&text).map_err(|err| AppError::Config {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;

    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(dir: &str, name: &str, text: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn unreadable_config_is_an_error() {
        let dir = std::env::temp_dir().join(format!("goh-config-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert!(read_file(&dir).is_err());
        assert!(read_file(&dir.join("missing.toml")).unwrap().is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn defaults() {
        let config = CommentConfig::default();
        let language = Language::JsTs;
        assert_eq!(config.max_lines, 3);
        assert_eq!(
            config.canonical_keyword("NOTE", language).as_deref(),
            Some("NOTE")
        );
        assert_eq!(
            config.canonical_keyword("todo", language).as_deref(),
            Some("TODO")
        );
        assert_eq!(
            config.canonical_keyword("ToDo", language).as_deref(),
            Some("TODO")
        );
        assert_eq!(
            config.canonical_keyword("to-do", language).as_deref(),
            Some("TODO")
        );
        assert_eq!(
            config.canonical_keyword("Fix-Me", language).as_deref(),
            Some("FIXME")
        );
        assert_eq!(
            config
                .canonical_keyword("safety", Language::Rust)
                .as_deref(),
            Some("SAFETY")
        );
        assert_eq!(config.canonical_keyword("SAFETY", language), None);
        assert_eq!(config.canonical_keyword("BUGFIX", language), None);
        assert_eq!(config.canonical_keyword("to_do", language), None);
    }

    #[test]
    fn parse_config() {
        let path = write_file("goh-config-test", CONFIG_FILE, DEFAULT_CONFIG);
        let config = CommentConfig::load(Some(&path), None).unwrap();
        assert_eq!(config.max_lines, 3);
        assert_eq!(
            config.canonical_keyword("to-do", Language::JsTs).as_deref(),
            Some("TODO")
        );
        assert_eq!(
            config
                .canonical_keyword("SAFETY", Language::Rust)
                .as_deref(),
            Some("SAFETY")
        );
        assert_eq!(config.canonical_keyword("SAFETY", Language::JsTs), None);
    }

    #[test]
    fn keyword_table_adds_new_word() {
        let path = write_file(
            "goh-config-test-3",
            CONFIG_FILE,
            "[comments.keywords]\nBUGFIX = [\"bug-fix\"]\n",
        );
        let config = CommentConfig::load(Some(&path), None).unwrap();
        let language = Language::JsTs;
        assert_eq!(
            config.canonical_keyword("bug-fix", language).as_deref(),
            Some("BUGFIX")
        );
        assert_eq!(
            config.canonical_keyword("BUGFix", language).as_deref(),
            Some("BUGFIX")
        );
        assert_eq!(config.canonical_keyword("TODO", language), None);
    }

    #[test]
    fn lowercase_key_is_uppercased() {
        let path = write_file(
            "goh-config-test-4",
            CONFIG_FILE,
            "[comments.keywords]\nwarning = [\"warn-me\"]\n",
        );
        let config = CommentConfig::load(Some(&path), None).unwrap();
        assert_eq!(
            config
                .canonical_keyword("warn-me", Language::JsTs)
                .as_deref(),
            Some("WARNING")
        );
    }

    #[test]
    fn missing_file_is_default() {
        let config = CommentConfig::load(Some(Path::new("no/such/goh.toml")), None).unwrap();
        assert_eq!(config.max_lines, 3);
    }

    #[test]
    fn project_file_overrides_global() {
        let global = write_file(
            "goh-config-test-5",
            CONFIG_FILE,
            "[comments]\nmax_lines = 5\n[comments.keywords]\nNOTE = []\n",
        );
        let project = write_file(
            "goh-config-test-6",
            "goh.toml",
            "[comments]\nmax_lines = 7\n",
        );
        let config = CommentConfig::load(Some(&global), Some(&project)).unwrap();
        let language = Language::JsTs;
        assert_eq!(config.max_lines, 7);
        assert_eq!(
            config.canonical_keyword("NOTE", language).as_deref(),
            Some("NOTE")
        );
        assert_eq!(config.canonical_keyword("TODO", language), None);
    }

    #[test]
    fn project_keywords_replace_global_table() {
        let global = write_file(
            "goh-config-test-7",
            CONFIG_FILE,
            "[comments.keywords]\nNOTE = []\nTODO = []\n",
        );
        let project = write_file(
            "goh-config-test-8",
            "goh.toml",
            "[comments.keywords]\nFIXME = []\n",
        );
        let config = CommentConfig::load(Some(&global), Some(&project)).unwrap();
        let language = Language::JsTs;
        assert_eq!(
            config.canonical_keyword("FIXME", language).as_deref(),
            Some("FIXME")
        );
        assert_eq!(config.canonical_keyword("NOTE", language), None);
    }

    #[test]
    fn unknown_keyword_language_is_an_error() {
        let path = write_file(
            "goh-config-test-language",
            CONFIG_FILE,
            "[comments.keywords]\nSAFETY = { language = \"cobol\" }\n",
        );
        let err = CommentConfig::load(Some(&path), None).unwrap_err();
        assert!(err.to_string().contains("cobol"), "{err}");
    }

    #[test]
    fn broken_config_is_an_error() {
        let path = write_file("goh-config-test-9", CONFIG_FILE, "[comments\n");
        let err = CommentConfig::load(Some(&path), None).unwrap_err();
        assert!(err.to_string().contains("goh-config-test-9"), "{err}");
    }

    #[test]
    fn unknown_top_level_key_is_an_error() {
        let path = write_file("goh-config-test-12", CONFIG_FILE, "[other]\nvalue = 1\n");
        let err = CommentConfig::load(Some(&path), None).unwrap_err();
        assert!(err.to_string().contains("other"), "{err}");
    }

    #[test]
    fn unknown_key_in_comments_is_an_error() {
        let path = write_file(
            "goh-config-test-11",
            CONFIG_FILE,
            "[comments]\nmax_lines = 2\nunknown = 1\n",
        );
        let err = CommentConfig::load(Some(&path), None).unwrap_err();
        assert!(err.to_string().contains("unknown"), "{err}");
    }

    #[test]
    fn wrong_value_type_is_an_error() {
        let path = write_file(
            "goh-config-test-13",
            CONFIG_FILE,
            "[comments]\nmax_lines = \"many\"\n",
        );
        assert!(CommentConfig::load(Some(&path), None).is_err());
    }

    #[test]
    fn doc_paths_default_to_empty() {
        assert_eq!(
            CommentConfig::default().plain_doc_for("src/components/Button.svelte"),
            PlainDocs::Forbidden
        );
    }

    #[test]
    fn doc_paths_match_directory_prefixes() {
        let path = write_file(
            "goh-config-test-doc",
            CONFIG_FILE,
            "[comments]\ndoc_paths = [\"src/components/**\", \"lib/**\"]\n",
        );
        let config = CommentConfig::load(Some(&path), None).unwrap();

        assert_eq!(
            config.plain_doc_for("src/components/Button.svelte"),
            PlainDocs::Allowed
        );
        assert_eq!(
            config.plain_doc_for("src\\components\\Button.svelte"),
            PlainDocs::Allowed
        );
        assert_eq!(config.plain_doc_for("./lib/a.ts"), PlainDocs::Allowed);
        assert_eq!(config.plain_doc_for("src/App.svelte"), PlainDocs::Forbidden);
        assert_eq!(
            config.plain_doc_for("src/componentsx/a.ts"),
            PlainDocs::Forbidden
        );
    }

    #[test]
    fn empty_doc_pattern_matches_nothing() {
        let path = write_file(
            "goh-config-test-doc-empty",
            CONFIG_FILE,
            "[comments]\ndoc_paths = [\"/**\"]\n",
        );
        let config = CommentConfig::load(Some(&path), None).unwrap();
        assert_eq!(config.plain_doc_for("a.ts"), PlainDocs::Forbidden);
    }

    #[test]
    fn default_directives_cover_common_tools() {
        let directives = Directives::default();
        assert!(directives.matches(" eslint-disable-next-line"));
        assert!(directives.matches(" noqa: E501"));
        assert!(directives.matches(" node:coverage disable"));
        assert!(directives.matches(" deno-fmt-ignore"));
        assert!(directives.matches(" swiftlint:disable all"));
        assert!(directives.matches(" CHECKSTYLE:OFF"));
        assert!(directives.matches(" NOPMD"));
        assert!(!directives.matches(" just a note"));
    }

    #[test]
    fn at_annotations_are_directives_without_a_list_entry() {
        let directives = Directives::default();
        assert!(directives.matches(" @vitest-environment node"));
        assert!(directives.matches(" @vite-ignore"));
        assert!(directives.matches(" @phpstan-ignore-next-line"));
        assert!(directives.matches(" @__PURE__"));
        assert!(!directives.matches(" @ note"));
        assert!(directives.matches_block(" @__PURE__"));
        assert!(!directives.matches_block(" @param {string} a"));
        assert!(!directives.matches_block(" @description text"));
    }

    #[test]
    fn config_directives_extend_builtins() {
        let path = write_file(
            "goh-config-test-directives",
            CONFIG_FILE,
            "[comments]\ndirectives = [\"team-lint:\", \"  \", \"MYTOOL-IGNORE\"]\n",
        );
        let config = CommentConfig::load(Some(&path), None).unwrap();
        assert!(config.directives.matches(" team-lint: all"));
        assert!(config.directives.matches(" mytool-ignore reason"));
        assert!(config.directives.matches(" prettier-ignore"));
        assert!(!config.directives.matches(" "));
    }

    #[test]
    fn project_directives_extend_global() {
        let global = write_file(
            "goh-config-test-directives-global",
            CONFIG_FILE,
            "[comments]\ndirectives = [\"global-lint:\"]\n",
        );
        let project = write_file(
            "goh-config-test-directives-project",
            "goh.toml",
            "[comments]\ndirectives = [\"project-lint:\"]\n",
        );
        let config = CommentConfig::load(Some(&global), Some(&project)).unwrap();
        assert!(config.directives.matches(" global-lint: x"));
        assert!(config.directives.matches(" project-lint: x"));
    }
}
