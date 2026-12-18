use std::{collections::BTreeMap, path::Path};

use serde::Deserialize;

use crate::{error::AppError, syntax::Language};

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
pub(crate) struct CommentsFile {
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
            if let Some(file) = crate::config::read_file(path)? {
                config.apply(file).map_err(|message| AppError::Config {
                    path: path.display().to_string(),
                    message,
                })?;
            }
        }

        Ok(config)
    }

    fn apply(&mut self, file: crate::config::FileConfig) -> Result<(), String> {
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

#[cfg(test)]
mod tests;
