use std::path::Path;

use crate::syntax::Language;

const WHOLE_FILE_NAMES: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
    "pyproject.toml",
    "poetry.lock",
    "uv.lock",
    "pdm.lock",
    "Pipfile",
    "Pipfile.lock",
    "go.mod",
    "go.sum",
    "Gemfile",
    "Gemfile.lock",
    "composer.json",
    "composer.lock",
    "pubspec.yaml",
    "pubspec.lock",
    "mix.exs",
    "mix.lock",
    "flake.lock",
    "deno.json",
    "deno.jsonc",
    "deno.lock",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
    "gradle.lockfile",
    "packages.lock.json",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FilePolicy {
    Syntax(Language),
    Heuristics,
    WholeFile,
    Review,
}

impl FilePolicy {
    pub(crate) fn from_path(file: &str) -> Self {
        let path = Path::new(file);
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if is_whole_file(name) {
            return Self::WholeFile;
        }
        if let Some(language) = Language::from_path(path) {
            return Self::Syntax(language);
        }
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match extension.as_str() {
            "svelte" | "html" | "htm" | "css" => Self::Heuristics,
            _ => Self::Review,
        }
    }
}

fn is_whole_file(name: &str) -> bool {
    WHOLE_FILE_NAMES.contains(&name)
        || name.ends_with(".lock")
        || name.ends_with("-lock.json")
        || name.ends_with("-lock.yaml")
        || name.ends_with("-lock.toml")
}
