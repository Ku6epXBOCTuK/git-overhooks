mod comments;

pub use comments::{DEFAULT_CONFIG, Remove, Report, check, help, print_report, rewrite};

pub const NAME: &str = "comments";
pub const SCRIPT_NAME: &str = "01-comments.sh";
pub const HOOK_NAME: &str = "pre-commit";
pub const DESCRIPTION: &str = "comment rules";
pub const LONG_ABOUT: &str = "Enforce comment rules: keyword, length, ascii.";

#[cfg(test)]
fn test_app(name: &str) -> goh_core::AppPaths {
    goh_core::AppPaths::new(
        std::env::temp_dir().join(format!("goh-test-app-{name}-{}", std::process::id())),
    )
}
