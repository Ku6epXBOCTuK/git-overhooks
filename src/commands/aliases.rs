use std::{collections::BTreeMap, ffi::OsString, path::Path, process::Command};

use goh_core::{
    AppPaths, CONFIG_FILE,
    config::{Section, read_section},
};

use crate::error::{AppError, FailureCode};

fn read_aliases(app: &AppPaths) -> Result<BTreeMap<String, String>, AppError> {
    let config = &app.dir().join(CONFIG_FILE);
    Ok(read_section::<BTreeMap<String, String>>(config, Section::Aliases)?.unwrap_or_default())
}

fn parse_target<'a>(name: &str, value: &'a str, config: &Path) -> Result<Vec<&'a str>, AppError> {
    let words: Vec<&str> = value.split_whitespace().collect();

    if words.is_empty() {
        return Err(AppError::Config {
            path: config.display().to_string(),
            message: format!("[aliases].{name} is empty"),
        });
    }

    Ok(words)
}

pub(super) fn command_alias(args: &[OsString], app: &AppPaths) -> Result<(), AppError> {
    let config = app.dir().join(CONFIG_FILE);
    let aliases = read_aliases(app)?;
    let Some(name) = args.first().and_then(|arg| arg.to_str()) else {
        return Err(AppError::InvalidArgument(
            "unknown subcommand or alias; run `goh --help`".to_string(),
        ));
    };
    let Some(value) = aliases.get(name) else {
        return Err(AppError::InvalidArgument(format!(
            "unknown subcommand or alias '{name}'; run `goh --help`"
        )));
    };

    let words = parse_target(name, value, &config)?;
    let status = Command::new(words[0])
        .args(&words[1..])
        .args(&args[1..])
        .status()
        .map_err(|err| AppError::Unknown(format!("failed to run '{}': {err}", words[0])))?;

    if !status.success() {
        return Err(AppError::AliasFailed(FailureCode::from_status(status)));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::test_app;
    use std::fs;

    fn os_args(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn empty_target_is_a_config_error() {
        let error = parse_target("fix", "  ", Path::new("goh.toml")).unwrap_err();
        assert!(
            error.to_string().contains("[aliases].fix is empty"),
            "{error}"
        );
    }

    #[test]
    fn unknown_alias_is_reported() {
        let app = test_app("alias-unknown");
        let _ = fs::remove_dir_all(app.dir());
        fs::create_dir_all(app.dir()).unwrap();

        let error = command_alias(&os_args(&["nope", "arg"]), &app).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("unknown subcommand or alias 'nope'"),
            "{error}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn alias_propagates_exit_code() {
        let app = test_app("alias-status");
        let _ = fs::remove_dir_all(app.dir());
        fs::create_dir_all(app.dir()).unwrap();
        fs::write(
            app.dir().join(CONFIG_FILE),
            "[aliases]\nfail = \"cmd /C exit 7\"\n",
        )
        .unwrap();

        let error = command_alias(&os_args(&["fail", "extra"]), &app).unwrap_err();
        assert!(matches!(error, AppError::AliasFailed(code) if code.get() == 7));
    }

    #[cfg(unix)]
    #[test]
    fn alias_propagates_exit_code() {
        let app = test_app("alias-status");
        let _ = fs::remove_dir_all(app.dir());
        fs::create_dir_all(app.dir()).unwrap();
        fs::write(app.dir().join(CONFIG_FILE), "[aliases]\nfail = \"false\"\n").unwrap();

        let error = command_alias(&os_args(&["fail", "extra"]), &app).unwrap_err();
        assert!(matches!(error, AppError::AliasFailed(code) if code.get() == 1));
    }
}
