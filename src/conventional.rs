use crate::error::AppError;

fn single_line<'a>(value: &'a str, label: &str) -> Result<&'a str, AppError> {
    let value = value.trim();

    if value.is_empty() || value.contains(['\r', '\n']) {
        return Err(AppError::InvalidArgument(format!(
            "{label} must be one non-empty line"
        )));
    }

    Ok(value)
}

fn token<'a>(value: &'a str, label: &str) -> Result<&'a str, AppError> {
    let value = single_line(value, label)?;

    if value.contains(['(', ')', ':']) {
        return Err(AppError::InvalidArgument(format!(
            "{label} must not contain (, ) or :"
        )));
    }

    Ok(value)
}

pub(crate) fn subject(
    commit_type: &str,
    message: &str,
    scope: Option<&str>,
) -> Result<String, AppError> {
    let commit_type = token(commit_type, "type")?;
    let message = single_line(message, "message")?;
    let Some(scope) = scope else {
        return Ok(format!("{commit_type}: {message}"));
    };
    let scope = token(scope, "scope")?;
    Ok(format!("{commit_type}({scope}): {message}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subject_joins_type_scope_and_message() {
        assert_eq!(
            subject("fix", "bug", Some("parser")).unwrap(),
            "fix(parser): bug"
        );
    }

    #[test]
    fn subject_omits_absent_scope() {
        assert_eq!(subject("docs", "meant", None).unwrap(), "docs: meant");
    }

    #[test]
    fn subject_trims_parts() {
        assert_eq!(
            subject(" fix ", " bug ", Some(" parser ")).unwrap(),
            "fix(parser): bug"
        );
    }

    #[test]
    fn subject_rejects_empty_and_multiline_parts() {
        assert!(subject("", "bug", None).is_err());
        assert!(subject("fix", "", None).is_err());
        assert!(subject("fix", "bug\nbody", None).is_err());
        assert!(subject("fix", "bug", Some("")).is_err());
    }

    #[test]
    fn subject_rejects_delimiters_in_type_and_scope() {
        assert!(subject("fix:ui", "bug", None).is_err());
        assert!(subject("fix(ui)", "bug", None).is_err());
        assert!(subject("fix", "bug", Some("ui)")).is_err());
    }
}
