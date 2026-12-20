use std::path::Path;

/// NOTE: core patterns are never overridable: they point at service data
/// (version control databases, OS leftovers) that must never be scanned.
pub(crate) const CORE_PATTERNS: &[&str] = &[
    ".git",
    ".svn",
    ".hg",
    ".bzr",
    ".DS_Store",
    "Thumbs.db",
    "$RECYCLE.BIN",
];

pub const DEFAULT_IGNORE: &str = r#"# Global ignore patterns for goh.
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

#[derive(Debug, Clone)]
pub(crate) struct Pattern {
    pub(crate) text: String,
    pub(crate) negated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Negation {
    Allowed,
    Forbidden,
}

#[derive(Debug, Clone)]
pub struct Ignores {
    pub(crate) core: Vec<String>,
    pub(crate) patterns: Vec<Pattern>,
    /// NOTE: nested .gitignore patterns are inserted here, after the root
    /// .gitignore and before the global and project files, so a ! rule in
    /// .gohignore still re-includes what a nested gitignore ignores.
    pub(crate) nested_at: usize,
}

impl Ignores {
    #[must_use]
    pub fn for_root(root: &Path, app: &crate::AppPaths) -> Self {
        Self::load(root, &app.dir().join(crate::IGNORE_FILE))
    }

    /// NOTE: every source is merged, so a path is ignored when any of them
    /// matches it. Later sources win, so an explicit project rule overrides
    /// the global one and the gitignore.
    pub fn load(root: &Path, global_ignore: &Path) -> Self {
        let core = CORE_PATTERNS.iter().map(ToString::to_string).collect();

        let mut patterns = Vec::new();

        // NOTE: .gitignore is read one-way. Its re-include rules talk about
        // tracked files, not about goh, so they are dropped here.
        if let Some(found) = read_patterns(&root.join(".gitignore"), Negation::Forbidden) {
            patterns.extend(found);
        }

        let nested_at = patterns.len();

        if let Some(found) = read_patterns(global_ignore, Negation::Allowed) {
            patterns.extend(found);
        }

        if let Some(found) = read_patterns(&root.join(".gohignore"), Negation::Allowed) {
            patterns.extend(found);
        }

        Self {
            core,
            patterns,
            nested_at,
        }
    }

    /// NOTE: the walk calls this for each directory it enters. Patterns are
    /// rewritten against the root, so they match only there and need no cleanup
    /// on exit; a missing file is normal and is not an error.
    pub(crate) fn add_nested_gitignore(&mut self, dir: &str, path: &Path) {
        self.add_nested(dir, path, Negation::Forbidden);
    }

    /// NOTE: a nested .gohignore is a project rule like the root one, so its
    /// ! rules work and it is appended after the root and global files: a
    /// deeper file wins over a shallower one, both win over the root files.
    pub(crate) fn add_nested_gohignore(&mut self, dir: &str, path: &Path) {
        self.add_nested(dir, path, Negation::Allowed);
    }

    fn add_nested(&mut self, dir: &str, path: &Path, negation: Negation) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };

        let scoped: Vec<Pattern> = text
            .lines()
            .filter_map(|line| normalize(line, negation))
            .map(|pattern| Pattern {
                text: scoped(dir, &pattern.text),
                negated: pattern.negated,
            })
            .collect();

        if negation == Negation::Allowed {
            self.patterns.extend(scoped);
        } else {
            for (index, pattern) in scoped.into_iter().enumerate() {
                self.patterns.insert(self.nested_at + index, pattern);
            }
        }
    }

    #[must_use]
    pub fn matches(&self, path: &str) -> bool {
        let path = path.replace('\\', "/");
        let path = path.trim_start_matches("./").to_string();

        if self
            .core
            .iter()
            .any(|pattern| pattern_matches_path(pattern, &path))
        {
            return true;
        }

        let mut ignored = false;

        for pattern in &self.patterns {
            if pattern_matches_path(&pattern.text, &path) {
                ignored = !pattern.negated;
            }
        }

        ignored
    }
}

fn read_patterns(path: &Path, negation: Negation) -> Option<Vec<Pattern>> {
    let text = std::fs::read_to_string(path).ok()?;
    let patterns: Vec<Pattern> = text
        .lines()
        .filter_map(|line| normalize(line, negation))
        .collect();

    if patterns.is_empty() {
        return None;
    }

    Some(patterns)
}

fn normalize(raw: &str, negation: Negation) -> Option<Pattern> {
    let line = raw.trim();

    if line.is_empty() || line.starts_with('#') {
        return None;
    }

    let (negated, line) = match line.strip_prefix('!') {
        Some(rest) if negation == Negation::Allowed => (true, rest.trim()),
        Some(_) => return None,
        None => (false, line),
    };

    let line = line.trim_end_matches('/');
    let line = line.strip_suffix("/**").unwrap_or(line);

    if line.is_empty() {
        return None;
    }

    Some(Pattern {
        text: line.to_string(),
        negated,
    })
}

/// NOTE: a pattern with a slash (leading or inner) is anchored to its
/// .gitignore directory, one without matches by name at any depth below it.
/// Trailing slashes and /** are already stripped by normalize.
fn scoped(dir: &str, text: &str) -> String {
    if text.contains('/') {
        format!("{dir}/{}", text.trim_start_matches('/'))
    } else {
        format!("{dir}/**/{text}")
    }
}

#[must_use]
pub fn pattern_matches_path(pattern: &str, path: &str) -> bool {
    if pattern_matches(pattern, path) {
        return true;
    }

    let mut current = path;

    while let Some(index) = current.rfind('/') {
        current = &current[..index];

        if pattern_matches(pattern, current) {
            return true;
        }
    }

    false
}

fn pattern_matches(pattern: &str, path: &str) -> bool {
    let anchored = pattern.starts_with('/') || pattern.trim_start_matches('/').contains('/');
    let pattern = pattern.trim_start_matches('/');

    if !anchored {
        let name = path.rsplit('/').next().unwrap_or(path);

        if glob_match(pattern, name) {
            return true;
        }
    }

    if glob_match(pattern, path) {
        return true;
    }

    let prefix = format!("{pattern}/");
    glob_match(&prefix, path) || path.starts_with(&prefix)
}

#[must_use]
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    matches_from(&pattern, &text)
}

fn matches_from(pattern: &[char], text: &[char]) -> bool {
    if pattern.is_empty() {
        return text.is_empty();
    }

    match pattern[0] {
        '*' if pattern.len() > 1 && pattern[1] == '*' => {
            let rest = &pattern[2..];
            let next = if rest.first() == Some(&'/') {
                &rest[1..]
            } else {
                rest
            };

            if matches_from(next, text) {
                return true;
            }

            for index in 1..=text.len() {
                if matches_from(next, &text[index..]) {
                    return true;
                }
            }

            false
        }
        '*' => {
            let rest = &pattern[1..];

            for index in 0..=text.len() {
                if matches_from(rest, &text[index..]) {
                    return true;
                }
            }

            false
        }
        '?' => !text.is_empty() && matches_from(&pattern[1..], &text[1..]),
        ch => !text.is_empty() && text[0] == ch && matches_from(&pattern[1..], &text[1..]),
    }
}

#[cfg(test)]
mod tests;
