use super::*;

fn ignores(patterns: &[&str]) -> Ignores {
    let patterns: Vec<Pattern> = patterns
        .iter()
        .filter_map(|pattern| normalize(pattern, Negation::Allowed))
        .collect();
    Ignores {
        core: Vec::new(),
        nested_at: patterns.len(),
        patterns,
    }
}

#[test]
fn directory_name_anywhere() {
    let ig = ignores(&["node_modules", "target"]);
    assert!(ig.matches("node_modules"));
    assert!(ig.matches("web/node_modules"));
    assert!(ig.matches("node_modules/pkg/index.js"));
    assert!(ig.matches("crates/core/target/debug/x.rs"));
    assert!(!ig.matches("src/target_helper.rs"));
    assert!(!ig.matches("src/main.rs"));
}

#[test]
fn glob_and_anchored() {
    let ig = ignores(&["*.log", "/build"]);
    assert!(ig.matches("debug.log"));
    assert!(ig.matches("logs/debug.log"));
    assert!(!ig.matches("logs/debug.txt"));
    assert!(ig.matches("build"));
    assert!(!ig.matches("crates/build/main.rs"));
}

#[test]
fn double_star() {
    let ig = ignores(&["dist/**"]);
    assert!(ig.matches("dist"));
    assert!(ig.matches("dist/app.js"));
}

#[test]
fn ignores_comments_and_keeps_negation() {
    assert!(normalize("# comment", Negation::Allowed).is_none());
    assert_eq!(
        normalize("  dist/ ", Negation::Allowed)
            .as_ref()
            .map(|p| p.text.as_str()),
        Some("dist")
    );
    assert_eq!(
        normalize("dist/**", Negation::Allowed)
            .as_ref()
            .map(|p| p.text.as_str()),
        Some("dist")
    );
    let negated = normalize("!keep.js", Negation::Allowed).expect("negation");
    assert!(negated.negated);
    assert_eq!(negated.text, "keep.js");
}

#[test]
fn negation_is_dropped_when_not_allowed() {
    assert!(normalize("!keep.js", Negation::Forbidden).is_none());
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(name), text).unwrap();
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn merges_global_project_and_gitignore() {
    let base = temp_dir("goh-ignore-test");
    let root = base.join("repo");
    let global = base.join("ignore");

    write(&root, ".gohignore", "scratch\n");
    write(&root, ".gitignore", "build\n");
    write(&base, "ignore", "work\nnode_modules\n");

    let ig = Ignores::load(&root, &global);
    assert!(ig.matches("scratch/a.rs"));
    assert!(ig.matches("build/a.rs"));
    assert!(ig.matches("work/a.rs"));
    assert!(ig.matches("node_modules/pkg/index.js"));
    assert!(!ig.matches("src/main.rs"));
}

#[test]
fn core_patterns_cannot_be_reincluded() {
    let base = temp_dir("goh-ignore-test-3");
    let root = base.join("repo");
    write(&root, ".gohignore", "!.git\n");

    let ig = Ignores::load(&root, &base.join("ignore"));
    assert!(ig.matches(".git/config"));
    assert!(ig.matches(".DS_Store"));
}

#[test]
fn negation_in_project_file_reincludes_path() {
    let base = temp_dir("goh-ignore-test-4");
    let root = base.join("repo");
    write(&base, "ignore", "coverage\n");
    write(&root, ".gohignore", "!coverage\n");

    let ig = Ignores::load(&root, &base.join("ignore"));
    assert!(!ig.matches("coverage/report.rs"));
}

#[test]
fn negation_in_gitignore_is_not_applied() {
    let base = temp_dir("goh-ignore-test-5");
    let root = base.join("repo");
    write(&base, "ignore", "coverage\n");
    write(&root, ".gitignore", "!coverage\n");

    let ig = Ignores::load(&root, &base.join("ignore"));
    assert!(ig.matches("coverage/report.rs"));
}

#[test]
fn nested_gitignore_patterns_are_scoped_to_their_directory() {
    let base = temp_dir("goh-ignore-test-7");
    let root = base.join("repo");
    write(&root.join("web"), ".gitignore", "/build\nlogs\n*.tmp\n");

    let mut ig = Ignores::load(&root, &base.join("ignore"));
    ig.add_nested_gitignore("web", &root.join("web/.gitignore"));

    // NOTE: anchored /build: only web/build itself
    assert!(ig.matches("web/build"));
    assert!(ig.matches("web/build/index.html"));
    assert!(!ig.matches("web/src/build/helper.rs"));
    // NOTE: unanchored logs: any depth below web/, nothing outside it
    assert!(ig.matches("web/logs/deep.log"));
    assert!(ig.matches("web/a/b/logs/deep.log"));
    assert!(!ig.matches("logs/top.log"));
    // NOTE: unanchored glob
    assert!(ig.matches("web/x/c.tmp"));
    assert!(!ig.matches("c.tmp"));
}

#[test]
fn gohignore_reincludes_nested_gitignore_paths() {
    let base = temp_dir("goh-ignore-test-8");
    let root = base.join("repo");
    write(&root.join("web"), ".gitignore", "build\n");
    write(&root, ".gohignore", "!web/build\n");

    let mut ig = Ignores::load(&root, &base.join("ignore"));
    ig.add_nested_gitignore("web", &root.join("web/.gitignore"));

    assert!(!ig.matches("web/build/app.js"));
}

#[test]
fn nested_gohignore_is_a_project_rule() {
    let base = temp_dir("goh-ignore-test-9");
    let root = base.join("repo");
    write(&base, "ignore", "coverage\n");
    write(&root, ".gohignore", "scratch\n");
    write(&root.join("web"), ".gohignore", "!coverage\nwebstuff\n");

    let mut ig = Ignores::load(&root, &base.join("ignore"));
    ig.add_nested_gohignore("web", &root.join("web/.gohignore"));

    // NOTE: ! re-includes what the global file ignores, inside web/ only
    assert!(!ig.matches("web/coverage/report.rs"));
    assert!(ig.matches("coverage/report.rs"));
    // NOTE: its own ignore, scoped to the directory
    assert!(ig.matches("web/x/webstuff/a.rs"));
    assert!(!ig.matches("webstuff/a.rs"));
    // NOTE: the root file still applies
    assert!(ig.matches("scratch/a.rs"));
}

#[test]
fn deeper_nested_gohignore_wins() {
    let base = temp_dir("goh-ignore-test-10");
    let root = base.join("repo");
    write(&root.join("web"), ".gohignore", "build\n");
    write(&root.join("web").join("app"), ".gohignore", "!build\n");

    let mut ig = Ignores::load(&root, &base.join("ignore"));
    ig.add_nested_gohignore("web", &root.join("web/.gohignore"));
    ig.add_nested_gohignore("web/app", &root.join("web/app/.gohignore"));

    assert!(ig.matches("web/lib/build/x.js"));
    assert!(!ig.matches("web/app/build/main.js"));
}

#[test]
fn non_ascii_and_empty_patterns_do_not_panic() {
    assert!(!pattern_matches_path("", "src/main.rs"));
    assert!(pattern_matches_path("*.тест", "src/a.тест"));
    assert!(pattern_matches_path("src/*.тест", "src/a.тест"));
    assert!(!pattern_matches_path("src/*.тест", "other/src/a.тест"));
}

#[test]
fn soft_default_file_covers_common_artifacts() {
    let base = temp_dir("goh-ignore-test-6");
    let root = base.join("repo");
    write(&base, "ignore", DEFAULT_IGNORE);

    let ig = Ignores::load(&root, &base.join("ignore"));
    assert!(ig.matches("node_modules/pkg/index.js"));
    assert!(ig.matches("target/debug/main.rs"));
    assert!(ig.matches("dist/app.js"));
    assert!(ig.matches(".venv/lib/python/site-packages/x.py"));
    assert!(ig.matches("web/.svelte-kit/ambient.d.ts"));
    assert!(ig.matches("web/.next/server/app.js"));
    assert!(ig.matches("web/.nuxt/dist/server.js"));
    assert!(ig.matches("web/.output/server/index.mjs"));
    assert!(ig.matches("web/.angular/cache/x.js"));
    assert!(ig.matches("web/.astro/content.d.ts"));
    assert!(ig.matches("web/.parcel-cache/x.js"));
    assert!(ig.matches("web/.expo/x.js"));
    assert!(ig.matches("infra/.terraform/providers/x"));
    assert!(ig.matches("src/__pycache__/mod.cpython-312.pyc"));
    assert!(ig.matches("src/.mypy_cache/x"));
    assert!(ig.matches("src/.ruff_cache/x"));
    assert!(ig.matches("vendor/lib.go"));
    assert!(!ig.matches("src/main.rs"));
    assert!(!ig.matches("src/env/main.rs"));
}
