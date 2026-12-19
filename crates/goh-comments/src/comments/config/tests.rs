use super::*;

use goh_core::CONFIG_FILE;

fn write_file(dir: &str, name: &str, text: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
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
