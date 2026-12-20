use crate::error::AppError;
use goh_core::git_util::git_error;

#[derive(Debug, Clone)]
pub(crate) struct Group {
    pub(crate) file: String,
    pub(crate) old_start: usize,
    pub(crate) new_start: usize,
    pub(crate) removed: Vec<String>,
    pub(crate) added: Vec<String>,
}

fn file_from_header(line: &str, prefix: &str, strip: &str) -> Option<String> {
    let rest = line.strip_prefix(prefix)?;

    if rest == "/dev/null" {
        return None;
    }

    let rest = rest.strip_prefix(strip).unwrap_or(rest);
    let rest = rest.trim_matches('"').split('\t').next().unwrap_or(rest);

    if rest.is_empty() {
        None
    } else {
        Some(rest.to_string())
    }
}

fn starts(header: &str) -> Option<(usize, usize)> {
    let rest = header.strip_prefix("@@ -")?;
    let old = rest.split([',', ' ']).next()?.parse().ok()?;
    let at = rest.find('+')? + 1;
    let new = rest[at..].split([',', ' ']).next()?.parse().ok()?;
    Some((old, new))
}

fn push_group(result: &mut Vec<Group>, group: &mut Option<Group>) {
    if let Some(group) = group.take() {
        result.push(group);
    }
}

pub(crate) fn groups(diff: &[u8]) -> Result<Vec<Group>, AppError> {
    let text = std::str::from_utf8(diff).map_err(|err| git_error("git diff", err.to_string()))?;
    let mut result = Vec::new();
    let mut group: Option<Group> = None;
    let mut file = String::new();

    for line in text.split('\n') {
        if line.starts_with("diff --git ") {
            push_group(&mut result, &mut group);
            file.clear();
            continue;
        }

        if line.starts_with("@@ ") {
            push_group(&mut result, &mut group);

            if let Some((old, new)) = starts(line) {
                group = Some(Group {
                    file: file.clone(),
                    old_start: old,
                    new_start: new,
                    removed: Vec::new(),
                    added: Vec::new(),
                });
            }

            continue;
        }

        if let Some(current) = group.as_mut() {
            if let Some(text) = line.strip_prefix('-') {
                current.removed.push(text.to_string());
            } else if let Some(text) = line.strip_prefix('+') {
                current.added.push(text.to_string());
            }

            continue;
        }

        if let Some(name) = file_from_header(line, "+++ ", "b/") {
            file = name;
        } else if file.is_empty()
            && let Some(name) = file_from_header(line, "--- ", "a/")
        {
            file = name;
        }
    }

    push_group(&mut result, &mut group);

    Ok(result)
}
