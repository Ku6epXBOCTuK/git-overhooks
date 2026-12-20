use super::*;
use std::fs;

fn write(dir: &str, text: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(dir);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(goh_core::CONFIG_FILE);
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
        Builtin::parse("Comments"),
        Some(Builtin::Check(Check::Comments))
    );
    assert_eq!(Builtin::parse("format"), None);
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
        Builtin::from_script("02-ascii.sh"),
        Some(Builtin::Check(Check::Ascii))
    );
    assert_eq!(
        Builtin::from_script("03-tasks.sh"),
        Some(Builtin::Action(Action::Tasks))
    );
    assert_eq!(Builtin::from_script("00-format.sh"), None);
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

    for name in ["comments", "ascii", "tasks"] {
        assert!(names.contains(&name), "{name}");
    }

    assert!(!names.contains(&"format"));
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
        "[hooks.repos]\n\"github.com/acme/*\" = [\"ascii\"]\n",
    );
    let config = HooksConfig::load(Some(&path), None).unwrap();

    assert!(config.is_disabled("github.com/acme/tool", "C:/repos/tool", Check::Ascii.into()));
    assert!(!config.is_disabled(
        "github.com/acme/tool",
        "C:/repos/tool",
        Check::Comments.into()
    ));
    assert!(!config.is_disabled(
        "github.com/other/tool",
        "C:/repos/tool",
        Check::Ascii.into()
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
    let global = write("goh-hooks-test-3", "[hooks]\ndisabled = [\"ascii\"]\n");
    let project = write("goh-hooks-test-4", "[hooks]\ndisabled = []\n");
    let config = HooksConfig::load(Some(&global), Some(&project)).unwrap();

    assert!(!config.is_disabled("github.com/acme/tool", "C:/repos/tool", Check::Ascii.into()));
}

#[test]
fn project_repos_add_to_global_ones() {
    let global = write(
        "goh-hooks-test-5",
        "[hooks.repos]\n\"github.com/acme/*\" = [\"ascii\"]\n",
    );
    let project = write(
        "goh-hooks-test-6",
        "[hooks.repos]\n\"github.com/other/tool\" = [\"comments\"]\n",
    );
    let config = HooksConfig::load(Some(&global), Some(&project)).unwrap();

    assert!(config.is_disabled("github.com/acme/tool", "C:/repos/tool", Check::Ascii.into()));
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
fn format_is_no_longer_a_builtin() {
    let path = write(
        "goh-hooks-test-format",
        "[hooks]\ndisabled = [\"format\"]\n",
    );
    let err = HooksConfig::load(Some(&path), None).unwrap_err();
    let text = err.to_string();
    assert!(text.contains("no longer a built-in"), "{text}");
    assert!(text.contains("00-format.sh"), "{text}");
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
        "[hooks.repos]\n\"C:/work/*\" = [\"ascii\"]\n",
    );
    let config = HooksConfig::load(Some(&path), None).unwrap();

    assert!(config.is_disabled(
        "github.com/acme/tool",
        "C:/work/group/tool",
        Check::Ascii.into()
    ));
    assert!(!config.is_disabled(
        "github.com/acme/tool",
        "C:/workshop/tool",
        Check::Ascii.into()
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
