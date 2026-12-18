use super::*;
use std::fs;

struct TestEnv {
    dir: PathBuf,
    managed: PathBuf,
    config: PathBuf,
    git: GitConfig,
}

impl TestEnv {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("goh-hooks-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let managed = dir.join("bin");
        let config = dir.join("goh.toml");
        let git = GitConfig {
            global: Some(dir.join("gitconfig")),
        };
        Self {
            dir,
            managed,
            config,
            git,
        }
    }

    fn manage(&self) {
        fs::create_dir_all(&self.managed).unwrap();
        self.git.set_global(&self.managed).unwrap();
    }

    fn install(&self, mode: InstallMode) -> Result<InstallOutcome, AppError> {
        install_global_at(&self.managed, &self.config, &self.git, mode)
    }

    fn uninstall(&self) -> Result<UninstallOutcome, AppError> {
        uninstall_global_at(&self.managed, &self.config, &self.git)
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn assert_same_dir(left: &Path, right: &Path) {
    assert!(
        same_dir(left, right),
        "expected {} to match {}",
        left.display(),
        right.display()
    );
}

#[test]
fn previous_path_round_trip_keeps_other_sections() {
    let env = TestEnv::new("round-trip");
    fs::write(&env.config, "[comments]\nmax_lines = 4\n").unwrap();

    save_previous_at(&env.config, Path::new("C:/other/hooks")).unwrap();
    assert_eq!(
        read_previous_at(&env.config).unwrap(),
        Some(PathBuf::from("C:/other/hooks"))
    );

    clear_previous_at(&env.config).unwrap();
    assert_eq!(read_previous_at(&env.config).unwrap(), None);
    let text = fs::read_to_string(&env.config).unwrap();
    assert!(text.contains("max_lines = 4"), "{text}");
    assert!(!text.contains("hooks_path"), "{text}");
}

#[test]
fn unreadable_config_is_not_replaced() {
    let env = TestEnv::new("unreadable");

    assert!(save_previous_at(&env.dir, Path::new("C:/other/hooks")).is_err());
}

#[test]
fn empty_previous_path_is_absent() {
    let env = TestEnv::new("empty");
    fs::write(&env.config, "[hooks_path]\nprevious = ''\n").unwrap();

    assert_eq!(read_previous_at(&env.config).unwrap(), None);
}

#[test]
fn classify_accepts_different_slashes() {
    assert_eq!(
        classify(
            Path::new(r"C:\Users\goh\bin"),
            Path::new("C:/Users/goh/bin")
        ),
        HooksPathStatus::Healthy
    );
}

#[test]
fn classify_ignores_trailing_slash() {
    assert_eq!(
        classify(
            Path::new("/home/goh/.config/goh/bin/"),
            Path::new("/home/goh/.config/goh/bin")
        ),
        HooksPathStatus::Healthy
    );
}

#[test]
fn classify_reports_other_path_as_drift() {
    let other = Path::new("/tmp/other");
    assert_eq!(
        classify(other, Path::new("/home/goh/.config/goh/bin")),
        HooksPathStatus::Drifted(other.to_path_buf())
    );
}

#[test]
fn uninstall_leaves_foreign_path_without_previous() {
    let env = TestEnv::new("foreign-no-previous");
    let foreign = env.dir.join("my-hooks");
    env.git.set_global(&foreign).unwrap();

    let outcome = env.uninstall().unwrap();

    let UninstallOutcome::Foreign(current) = outcome else {
        panic!("expected foreign outcome, got {outcome:?}");
    };
    assert_same_dir(&current, &foreign);
    assert_same_dir(&env.git.current_global().unwrap().unwrap(), &foreign);
}

#[test]
fn uninstall_leaves_foreign_path_with_previous() {
    let env = TestEnv::new("foreign-previous");
    let previous = env.dir.join("old-hooks");
    let foreign = env.dir.join("my-hooks");
    save_previous_at(&env.config, &previous).unwrap();
    env.git.set_global(&foreign).unwrap();

    let outcome = env.uninstall().unwrap();

    let UninstallOutcome::Foreign(current) = outcome else {
        panic!("expected foreign outcome, got {outcome:?}");
    };
    assert_same_dir(&current, &foreign);
    assert_same_dir(&env.git.current_global().unwrap().unwrap(), &foreign);
    assert_eq!(read_previous_at(&env.config).unwrap(), None);
}

#[test]
fn uninstall_removes_managed_path_without_previous() {
    let env = TestEnv::new("remove-no-previous");
    env.manage();

    let outcome = env.uninstall().unwrap();

    assert_eq!(outcome, UninstallOutcome::Removed);
    assert_eq!(env.git.current_global().unwrap(), None);
}

#[test]
fn uninstall_restores_previous_for_managed_path() {
    let env = TestEnv::new("restore");
    let previous = env.dir.join("old-hooks");
    save_previous_at(&env.config, &previous).unwrap();
    env.manage();

    let outcome = env.uninstall().unwrap();

    let UninstallOutcome::Restored(restored) = outcome else {
        panic!("expected restored outcome, got {outcome:?}");
    };
    assert_same_dir(&restored, &previous);
    assert_same_dir(&env.git.current_global().unwrap().unwrap(), &previous);
    assert_eq!(read_previous_at(&env.config).unwrap(), None);
}

#[test]
fn uninstall_removes_managed_path_when_previous_is_managed() {
    let env = TestEnv::new("previous-managed");
    save_previous_at(&env.config, &env.managed).unwrap();
    env.manage();

    let outcome = env.uninstall().unwrap();

    assert_eq!(outcome, UninstallOutcome::Removed);
    assert_eq!(env.git.current_global().unwrap(), None);
    assert_eq!(read_previous_at(&env.config).unwrap(), None);
}

#[test]
fn uninstall_clears_previous_when_path_is_missing() {
    let env = TestEnv::new("missing");
    save_previous_at(&env.config, &env.dir.join("old-hooks")).unwrap();

    let outcome = env.uninstall().unwrap();

    assert_eq!(outcome, UninstallOutcome::NotSet);
    assert_eq!(env.git.current_global().unwrap(), None);
    assert_eq!(read_previous_at(&env.config).unwrap(), None);
}

#[test]
fn uninstall_recognizes_managed_path_without_bin_directory() {
    let env = TestEnv::new("bin-missing");
    env.git.set_global(&env.managed).unwrap();

    let outcome = env.uninstall().unwrap();

    assert_eq!(outcome, UninstallOutcome::Removed);
    assert_eq!(env.git.current_global().unwrap(), None);
}

#[test]
fn install_records_previous_when_overwriting_foreign_path() {
    let env = TestEnv::new("overwrite");
    let foreign = env.dir.join("my-hooks");
    env.git.set_global(&foreign).unwrap();

    let outcome = env.install(InstallMode::Overwrite).unwrap();

    let InstallOutcome::Replaced(replaced) = outcome else {
        panic!("expected replaced outcome, got {outcome:?}");
    };
    assert_same_dir(&replaced, &foreign);
    assert_same_dir(&env.git.current_global().unwrap().unwrap(), &env.managed);
    let previous = read_previous_at(&env.config).unwrap().unwrap();
    assert_same_dir(&previous, &foreign);
}

#[test]
fn install_clears_stale_previous_when_setting_missing_path() {
    let env = TestEnv::new("set-missing");
    save_previous_at(&env.config, &env.dir.join("old-hooks")).unwrap();

    let outcome = env.install(InstallMode::KeepExisting).unwrap();

    assert_eq!(outcome, InstallOutcome::Set);
    assert_same_dir(&env.git.current_global().unwrap().unwrap(), &env.managed);
    assert_eq!(read_previous_at(&env.config).unwrap(), None);
}

#[test]
fn install_keeps_previous_when_path_is_already_managed() {
    let env = TestEnv::new("already-managed");
    let previous = env.dir.join("old-hooks");
    save_previous_at(&env.config, &previous).unwrap();
    env.manage();

    let outcome = env.install(InstallMode::KeepExisting).unwrap();

    assert_eq!(outcome, InstallOutcome::AlreadyManaged);
    assert_same_dir(&env.git.current_global().unwrap().unwrap(), &env.managed);
    let saved = read_previous_at(&env.config).unwrap().unwrap();
    assert_same_dir(&saved, &previous);
}

#[test]
fn install_without_overwrite_rejects_foreign_path() {
    let env = TestEnv::new("drift");
    let previous = env.dir.join("old-hooks");
    let foreign = env.dir.join("my-hooks");
    save_previous_at(&env.config, &previous).unwrap();
    env.git.set_global(&foreign).unwrap();

    let err = env.install(InstallMode::KeepExisting).unwrap_err();

    let AppError::HooksPathDrift { current, expected } = err else {
        panic!("expected drift error, got {err:?}");
    };
    assert_same_dir(&current, &foreign);
    assert_same_dir(&expected, &env.managed);
    assert_same_dir(&env.git.current_global().unwrap().unwrap(), &foreign);
    let saved = read_previous_at(&env.config).unwrap().unwrap();
    assert_same_dir(&saved, &previous);
}
