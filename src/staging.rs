use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::{
    error::AppError,
    git_util::{git, git_bytes, git_error, git_failed},
};

#[derive(Debug, Clone)]
pub struct Group {
    pub file: String,
    pub old_start: usize,
    pub new_start: usize,
    pub removed: Vec<String>,
    pub added: Vec<String>,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub removed: Vec<bool>,
    pub added: Vec<bool>,
}

impl Decision {
    pub fn any(&self) -> bool {
        self.removed
            .iter()
            .chain(self.added.iter())
            .any(|take| *take)
    }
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

pub fn groups(diff: &[u8]) -> Result<Vec<Group>, AppError> {
    let text = std::str::from_utf8(diff).map_err(|err| git_error("git diff", err.to_string()))?;
    let mut result = Vec::new();
    let mut group: Option<Group> = None;
    let mut file = String::new();
    let mut deleted = false;

    for line in text.split('\n') {
        if line.starts_with("diff --git ") {
            push_group(&mut result, &mut group);
            file.clear();
            deleted = false;
            continue;
        }
        if line.starts_with("deleted file mode") {
            deleted = true;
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
                    deleted,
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

fn strip_visibility(mut text: &str) -> &str {
    if let Some(rest) = text.strip_prefix("export ") {
        text = rest;
    }
    if let Some(rest) = text.strip_prefix("pub(") {
        if let Some(at) = rest.find(')')
            && let Some(rest) = rest[at + 1..].strip_prefix(' ')
        {
            text = rest;
        }
    } else if let Some(rest) = text.strip_prefix("pub ") {
        text = rest;
    }
    text
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeclarationKind {
    Import,
    Item,
    Binding,
}

fn declaration(line: &str) -> Option<DeclarationKind> {
    let line = line.trim_start();
    let text = strip_visibility(line);
    if text.starts_with("mod ") {
        return (!text.contains('{') && text.contains(';')).then_some(DeclarationKind::Import);
    }
    if text.starts_with("use ")
        || text.starts_with("extern crate ")
        || text.starts_with("import ")
        || (line.starts_with("export ") && line.contains(" from "))
        || (text.starts_with("const ") && text.contains("require("))
        || text.starts_with("require(")
    {
        return Some(DeclarationKind::Import);
    }
    if text.starts_with("struct ")
        || text.starts_with("enum ")
        || (text.starts_with("interface ") && text.contains('{'))
        || (text.starts_with("type ") && text.contains('='))
    {
        return Some(DeclarationKind::Item);
    }
    let binding = ["let ", "const ", "var "].iter().any(|prefix| {
        text.strip_prefix(prefix)
            .is_some_and(|rest| rest.trim_start().starts_with('{'))
    });
    let parameter = (text.contains("({") && text.contains("=>"))
        || (text.starts_with("function ") && text.contains("({"));
    (binding || parameter).then_some(DeclarationKind::Binding)
}

#[derive(Debug, Clone, Copy)]
struct OpenDeclaration {
    kind: DeclarationKind,
    braces: Option<usize>,
}

impl OpenDeclaration {
    fn new(kind: DeclarationKind) -> Self {
        Self { kind, braces: None }
    }

    fn feed(&mut self, text: &str) -> bool {
        for ch in text.chars() {
            match ch {
                '{' => self.braces = Some(self.braces.unwrap_or(0) + 1),
                '}' => {
                    if let Some(depth) = self.braces {
                        if depth == 1 {
                            return false;
                        }
                        self.braces = Some(depth - 1);
                    }
                }
                _ => {}
            }
        }
        !(self.braces.is_none()
            && (text.ends_with(';')
                || (self.kind == DeclarationKind::Import && text.contains(" from "))))
    }
}

fn attribute_end(lines: &[&str], start: usize) -> Option<usize> {
    if !lines[start].trim().starts_with("#[") {
        return None;
    }
    let mut depth = 0isize;
    let mut opened = false;
    for (offset, line) in lines[start..].iter().enumerate() {
        for ch in line.trim().chars() {
            if ch == '[' {
                depth += 1;
                opened = true;
            } else if ch == ']' {
                depth -= 1;
            }
        }
        if opened && depth <= 0 {
            return Some(start + offset + 1);
        }
    }
    Some(lines.len())
}

fn declaration_lines(source: &str) -> Vec<bool> {
    let lines: Vec<&str> = source.lines().collect();
    let mut result = vec![false; lines.len()];
    let mut open: Option<OpenDeclaration> = None;
    for (index, line) in lines.iter().enumerate() {
        let text = line.trim();
        if open.is_none()
            && let Some(kind) = declaration(text)
        {
            open = Some(OpenDeclaration::new(kind));
        }
        result[index] = open.is_some();
        if open.as_mut().is_some_and(|current| !current.feed(text)) {
            open = None;
        }
    }

    let mut j = 0;
    while j < lines.len() {
        let Some(mut end) = attribute_end(&lines, j) else {
            j += 1;
            continue;
        };
        let begin = j;
        loop {
            let mut k = end;
            while k < lines.len() && lines[k].trim().is_empty() {
                k += 1;
            }
            if k < lines.len()
                && let Some(next_end) = attribute_end(&lines, k)
            {
                end = next_end;
                continue;
            }
            if k < lines.len() && declaration(lines[k].trim()).is_some() {
                result[begin..end].fill(true);
            }
            break;
        }
        j = end;
    }

    result
}

const MAX_LCS_CELLS: usize = 4_000_000;

struct CharChange {
    removed: Option<(usize, char)>,
    added: Option<(usize, char)>,
}

fn char_changes(a: &str, b: &str) -> Option<Vec<CharChange>> {
    let left: Vec<char> = a.chars().collect();
    let right: Vec<char> = b.chars().collect();
    if left.len().saturating_mul(right.len()) > MAX_LCS_CELLS {
        return None;
    }
    let mut dp = vec![vec![0usize; right.len() + 1]; left.len() + 1];

    for i in 1..=left.len() {
        for j in 1..=right.len() {
            dp[i][j] = if left[i - 1] == right[j - 1] {
                dp[i - 1][j - 1] + 1
            } else {
                dp[i - 1][j].max(dp[i][j - 1])
            };
        }
    }

    let mut changes = Vec::new();
    let (mut i, mut j) = (left.len(), right.len());
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && left[i - 1] == right[j - 1] {
            i -= 1;
            j -= 1;
        } else if j > 0 && (i == 0 || dp[i][j - 1] >= dp[i - 1][j]) {
            changes.push(CharChange {
                removed: None,
                added: Some((j - 1, right[j - 1])),
            });
            j -= 1;
        } else {
            changes.push(CharChange {
                removed: Some((i - 1, left[i - 1])),
                added: None,
            });
            i -= 1;
        }
    }
    Some(changes)
}

fn inside_call(text: &str, index: usize) -> bool {
    let mut depth = 0isize;
    for ch in text.chars().take(index) {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
    }
    depth > 0
}

fn inside_string(text: &str, index: usize) -> bool {
    let mut quotes = 0usize;
    let mut escaped = false;
    for ch in text.chars().take(index) {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if matches!(ch, '"' | '\'' | '`') {
            quotes += 1;
        }
    }
    quotes % 2 == 1
}

fn digit_in_identifier(text: &str, index: usize) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let before = index.checked_sub(1).and_then(|at| chars.get(at));
    let after = chars.get(index + 1);
    [before, after]
        .into_iter()
        .flatten()
        .any(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '$'))
}

fn field_char(text: &str, index: usize, ch: char) -> bool {
    if ch == '.' {
        return true;
    }
    if ch.is_ascii_digit() {
        return digit_in_identifier(text, index) || inside_string(text, index);
    }
    ch.is_alphanumeric() || matches!(ch, '_' | '$')
}

fn argument_char(text: &str, index: usize, ch: char) -> bool {
    if ch.is_ascii_digit() {
        return digit_in_identifier(text, index)
            || inside_call(text, index)
            || inside_string(text, index);
    }
    if ch.is_alphanumeric() || matches!(ch, '_' | '$') {
        return inside_call(text, index);
    }
    matches!(
        ch,
        '.' | ',' | '\'' | '"' | '`' | ':' | '#' | '@' | '/' | ' '
    ) && inside_call(text, index)
}

fn pair_is(removed: &str, added: &str, rule: fn(&str, usize, char) -> bool) -> bool {
    char_changes(removed, added).is_some_and(|changes| {
        changes.into_iter().all(|change| {
            change.removed.is_none_or(|(at, ch)| rule(removed, at, ch))
                && change.added.is_none_or(|(at, ch)| rule(added, at, ch))
        })
    })
}

pub fn decide(group: &Group, source: &str) -> Decision {
    let declared = declaration_lines(source);
    let added: Vec<bool> = group
        .added
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let at = group.new_start + index;
            let is_declaration = declared.get(at.saturating_sub(1)).copied().unwrap_or(false);
            // NOTE: declaration text is not compared; the compiler checks it.
            text.trim().is_empty()
                || is_declaration
                || group.removed.get(index).is_some_and(|old| {
                    pair_is(old, text, argument_char) || pair_is(old, text, field_char)
                })
        })
        .collect();

    // NOTE: a group with added lines is a replacement; its removed lines are not deletions.
    let whole_replacement = !group.added.is_empty()
        && group.removed.len() != group.added.len()
        && added.iter().all(|take| *take);
    let removed = group
        .removed
        .iter()
        .enumerate()
        .map(|(index, old)| {
            group.added.is_empty()
                || old.trim().is_empty()
                || whole_replacement
                || (index < group.added.len() && added[index])
        })
        .collect();

    Decision { removed, added }
}

#[derive(Default)]
struct FileEdit {
    remove: BTreeSet<usize>,
    replace: BTreeMap<usize, String>,
    insert: BTreeMap<usize, Vec<String>>,
    delete_file: bool,
}

fn build_content(old: &[u8], edit: &FileEdit) -> Vec<u8> {
    let trailing = old.ends_with(b"\n") || old.is_empty();
    let mut lines: Vec<&[u8]> = old.split(|byte| *byte == b'\n').collect();
    if old.is_empty() {
        lines.clear();
    } else if old.ends_with(b"\n") {
        lines.pop();
    }

    let mut result: Vec<&[u8]> = Vec::new();
    if let Some(first) = edit.insert.get(&0) {
        result.extend(first.iter().map(String::as_bytes));
    }
    for (index, line) in lines.iter().enumerate() {
        let at = index + 1;
        if edit.remove.contains(&at) {
            if let Some(replacement) = edit.replace.get(&at) {
                result.push(replacement.as_bytes());
            }
        } else {
            result.push(line);
        }
        if let Some(extra) = edit.insert.get(&at) {
            result.extend(extra.iter().map(String::as_bytes));
        }
    }

    let mut content = Vec::new();
    for (index, line) in result.iter().enumerate() {
        if index > 0 {
            content.push(b'\n');
        }
        content.extend_from_slice(line);
    }
    if trailing && !result.is_empty() {
        content.push(b'\n');
    }
    content
}

fn git_stdin(root: &Path, args: &[&str], input: &[u8]) -> Result<Vec<u8>, AppError> {
    let command = format!("git {}", args.join(" "));
    let mut child = Command::new("git")
        .args(args)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| git_error(&command, err.to_string()))?;
    {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| git_error(&command, "stdin is not piped"))?;
        stdin
            .write_all(input)
            .map_err(|err| git_error(&command, err.to_string()))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|err| git_error(&command, err.to_string()))?;
    if !output.status.success() {
        return Err(git_failed(args, output.status, &output.stderr));
    }
    Ok(output.stdout)
}

pub fn apply(root: &Path, accepted: &[(Group, Decision)]) -> Result<(), AppError> {
    if accepted.is_empty() {
        return Ok(());
    }

    let mut files: BTreeMap<&str, FileEdit> = BTreeMap::new();
    for (group, decision) in accepted {
        let edit = files.entry(&group.file).or_default();
        for index in 0..group.removed.len() {
            let at = group.old_start + index;
            if decision.removed.get(index).copied().unwrap_or(false) {
                edit.remove.insert(at);
            }
            if decision.added.get(index).copied().unwrap_or(false) {
                edit.replace.insert(at, group.added[index].clone());
            }
        }
        let anchor = if group.removed.is_empty() {
            group.old_start
        } else {
            group.old_start + group.removed.len() - 1
        };
        for (index, text) in group.added.iter().enumerate().skip(group.removed.len()) {
            if decision.added.get(index).copied().unwrap_or(false) {
                edit.insert.entry(anchor).or_default().push(text.clone());
            }
        }
        if group.deleted && decision.removed.iter().all(|take| *take) {
            edit.delete_file = true;
        }
    }

    for (file, edit) in files {
        if edit.delete_file {
            git(root, &["update-index", "--force-remove", file])?;
            continue;
        }
        let args = ["ls-files", "--stage", "--", file];
        let staged = git(root, &args)?;
        let mode = match staged.first().and_then(|line| line.split(' ').next()) {
            Some(mode) => mode.to_string(),
            None => return Err(git_error("git ls-files --stage", "no index entry")),
        };
        let old = git_bytes(root, &["show", &format!(":{file}")])?;
        let content = build_content(&old, &edit);
        let hash = git_stdin(root, &["hash-object", "-w", "--stdin"], &content)?;
        let hash = String::from_utf8_lossy(&hash).trim().to_string();
        git(
            root,
            &[
                "update-index",
                "--cacheinfo",
                &format!("{mode},{hash},{file}"),
            ],
        )?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(diff: &str) -> Group {
        let groups = groups(diff.as_bytes()).unwrap();
        assert_eq!(groups.len(), 1, "{groups:?}");
        groups.into_iter().next().unwrap()
    }

    fn replacement(old: &str, new: &str) -> String {
        format!(
            "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-{old}\n+{new}\n"
        )
    }

    fn verdict(old: &str, new: &str) -> Decision {
        decide(&group(&replacement(old, new)), "")
    }

    fn git(root: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn repo(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("goh-staging-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q"]);
        git(&root, &["config", "user.email", "goh@example.com"]);
        git(&root, &["config", "user.name", "goh"]);
        git(&root, &["commit", "-q", "--allow-empty", "-m", "init"]);
        root
    }

    fn staged(root: &Path, path: &str) -> String {
        String::from_utf8(
            Command::new("git")
                .args(["show", &format!(":{path}")])
                .current_dir(root)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
    }

    #[test]
    fn module_block_is_not_a_declaration() {
        let source = "mod auto;\n\nmod tests {\n    fn a() {}\n}\n";
        assert_eq!(
            declaration_lines(source),
            vec![true, false, false, false, false]
        );
    }

    #[test]
    fn interface_fields_are_declarations() {
        let source =
            "interface Props {\n    projects: Project[];\n    client?: string;\n}\n\nlet x = 1;\n";
        assert_eq!(
            declaration_lines(source),
            vec![true, true, true, true, false, false]
        );
    }

    #[test]
    fn exported_interface_fields_are_declarations() {
        let source = "export interface ActivityView {\n\tsource: string;\n\tactor: string;\n}\n\nlet x = 1;\n";
        assert_eq!(
            declaration_lines(source),
            vec![true, true, true, true, false, false]
        );
    }

    #[test]
    fn struct_definition_with_attributes_is_a_declaration() {
        let source = "#[derive(Serialize, JsonSchema)]\n#[serde(rename_all = \"camelCase\")]\npub struct Health {\n    pub ok: bool,\n    pub app: &'static str,\n}\n\nfn tail() {}\n";
        assert_eq!(
            declaration_lines(source),
            vec![true, true, true, true, true, true, false, false]
        );
    }

    #[test]
    fn struct_visibility_and_shapes_are_declarations() {
        let source = "pub(crate) struct Pair(u32, String);\npub struct Unit;\nstruct Named {\n    a: u8,\n}\nlet x = 1;\n";
        assert_eq!(
            declaration_lines(source),
            vec![true, true, true, true, true, false]
        );
    }

    #[test]
    fn enum_definition_with_attributes_is_a_declaration() {
        let source = "#[derive(Debug, Clone, PartialEq, Eq)]\npub enum UserAction {\n    List,\n    Add { username: String },\n    Reset { username: String },\n}\n\nfn tail() {}\n";
        assert_eq!(
            declaration_lines(source),
            vec![true, true, true, true, true, true, false, false]
        );
    }

    #[test]
    fn enum_struct_variant_fields_are_declarations() {
        let source = "#[derive(Debug, Clone, PartialEq, Eq)]\npub enum UserAction {\n    List,\n    Add {\n        username: String,\n        admin: bool,\n    },\n    Reset {\n        username: String,\n    },\n    Grant {\n        username: String,\n        project_id: String,\n        role: String,\n    },\n    Revoke {\n        username: String,\n        project_id: String,\n    },\n    SetRole {\n        username: String,\n        admin: bool,\n    },\n}\n\nlet x = 1;\n";
        let mut expected = vec![true; 24];
        expected.extend([false, false]);
        assert_eq!(declaration_lines(source), expected);
    }

    #[test]
    fn visibility_qualified_imports_are_declarations() {
        let source = "pub(crate) use crate::staging;\npub(crate) mod auto;\nlet x = 1;\n";
        assert_eq!(declaration_lines(source), vec![true, true, false]);
    }

    #[test]
    fn multiline_attribute_attached_to_struct_is_a_declaration() {
        let source = "#[derive(\n    Serialize,\n)]\npub struct Health {\n    pub ok: bool,\n}\n\nlet x = 1;\n";
        assert_eq!(
            declaration_lines(source),
            vec![true, true, true, true, true, true, false, false]
        );
    }

    #[test]
    fn type_alias_fields_are_declarations() {
        let source =
            "type Props = {\n    projects: Project[];\n};\n\ntype Id = string;\nlet x = 1;\n";
        assert_eq!(
            declaration_lines(source),
            vec![true, true, true, false, true, false]
        );
    }

    #[test]
    fn destructuring_variables_are_declarations() {
        let source = "let {\n    projects,\n    client = $bindable(\"\"),\n}: Props = $props();\n\nlet x = 1;\n";
        assert_eq!(
            declaration_lines(source),
            vec![true, true, true, true, false, false]
        );
    }

    #[test]
    fn parameter_destructuring_is_a_declaration() {
        let source = "const read = ({ client, op }: Props) => client;\nfunction write({ actor }: Props) {}\nlet x = 1;\n";
        assert_eq!(declaration_lines(source), vec![true, true, false]);
    }

    #[test]
    fn object_literal_is_not_destructuring() {
        let source = "let x = { a: 1 };\nfoo({ a: 1 });\n";
        assert_eq!(declaration_lines(source), vec![false, false]);
    }

    #[test]
    fn parses_group_positions() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -12 +12 @@\n-old\n+new\n";
        let parsed = group(diff);
        assert_eq!(parsed.file, "a.rs");
        assert_eq!(parsed.old_start, 12);
        assert_eq!(parsed.new_start, 12);
        assert_eq!(parsed.removed, ["old"]);
        assert_eq!(parsed.added, ["new"]);
    }

    #[test]
    fn replacement_is_not_a_deletion() {
        let decision = verdict("if a > b {", "if a < b {");
        assert_eq!(decision.removed, [false]);
        assert_eq!(decision.added, [false]);
    }

    #[test]
    fn pure_deletion_is_staged() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +0,0 @@\n-if a > b {\n";
        let decision = decide(&group(diff), "if a > b {\n");
        assert_eq!(decision.removed, [true]);
        assert_eq!(decision.added, Vec::<bool>::new());
    }

    #[test]
    fn argument_replacement_is_staged() {
        let decision = verdict("foo(a, b);", "foo(a, c);");
        assert_eq!(decision.removed, [true]);
        assert_eq!(decision.added, [true]);
        let decision = verdict("&entry(", "&record(");
        assert_eq!(decision.removed, [true]);
        assert_eq!(decision.added, [true]);
    }

    #[test]
    fn field_replacement_is_staged() {
        let decision = verdict("let x = entity.field1;", "let x = entity.field2.field1;");
        assert_eq!(decision.removed, [true]);
        assert_eq!(decision.added, [true]);
    }

    #[test]
    fn blank_addition_is_staged() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -0,0 +2 @@\n+\n";
        let source = "fn a() {}\n\nfn b() {}\n";
        assert_eq!(decide(&group(diff), source).added, [true]);
    }

    #[test]
    fn blank_replacement_in_mixed_group_is_staged() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n-\n-if a > b {\n+if a < b {\n";
        let decision = decide(&group(diff), "if a < b {\n");
        assert_eq!(decision.removed, [true, false]);
        assert_eq!(decision.added, [false]);
    }

    #[test]
    fn pure_addition_is_skipped() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -0,0 +1 @@\n+let x = 1;\n";
        assert_eq!(decide(&group(diff), "let x = 1;\n").added, [false]);
    }

    #[test]
    fn import_addition_is_staged() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -0,0 +2 @@\n+    new::{ b ( c ) },\n";
        let source = "use crate::{\n    new::{ b ( c ) },\n    keep,\n};\n";
        assert_eq!(decide(&group(diff), source).added, [true]);
    }

    #[test]
    fn interface_addition_is_staged() {
        let root = repo("interface-addition");
        let base =
            "interface Props {\n    projects: Project[];\n    client?: string;\n}\n\nlet x = 1;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "interface Props {\n    projects: Project[];\n    client?: string;\n    actor?: string;\n}\n\nlet x = 1;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let planned: Vec<(Group, Decision)> = groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, worktree);
                (group, decision)
            })
            .collect();
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), worktree);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn exported_interface_addition_is_staged() {
        let root = repo("exported-interface-addition");
        let base = "export interface ActivityView {\n\tsource: string;\n}\n\nlet x = 1;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "export interface ActivityView {\n\tsource: string;\n\tclient: string;\n}\n\nlet x = 1;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let planned: Vec<(Group, Decision)> = groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, worktree);
                (group, decision)
            })
            .collect();
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), worktree);

        let _ = std::fs::remove_dir_all(&root);
    }

    fn stage_all(root: &Path, worktree: &str) -> String {
        let diff = git_bytes(root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let planned: Vec<(Group, Decision)> = groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, worktree);
                (group, decision)
            })
            .collect();
        apply(root, &planned).unwrap();
        staged(root, "a.rs")
    }

    #[test]
    fn struct_definition_addition_is_staged() {
        let root = repo("struct-addition");
        let base = "let tail = 1;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "#[derive(Serialize, JsonSchema)]\n#[serde(rename_all = \"camelCase\")]\npub struct Health {\n    pub ok: bool,\n    pub app: &'static str,\n}\n\nlet tail = 1;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn struct_directives_and_fields_are_staged_and_other_changes_skipped() {
        let root = repo("struct-changes");
        let base = "#[derive(Serialize)]\n#[serde(rename_all = \"snake_case\")]\npub struct Health {\n    pub ok: bool,\n    pub app: &'static str,\n}\n\nlet tail = 1;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "#[derive(Serialize, JsonSchema)]\n#[serde(rename_all = \"camelCase\")]\npub struct Health {\n    pub ok: bool,\n    pub version: &'static str,\n    pub instance_id: String,\n}\n\nlet tail = 2;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();
        let expected = "#[derive(Serialize, JsonSchema)]\n#[serde(rename_all = \"camelCase\")]\npub struct Health {\n    pub ok: bool,\n    pub version: &'static str,\n    pub instance_id: String,\n}\n\nlet tail = 1;\n";

        assert_eq!(stage_all(&root, worktree), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enum_definition_addition_is_staged() {
        let root = repo("enum-addition");
        let base = "let tail = 1;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "#[derive(Debug, Clone, PartialEq, Eq)]\npub enum UserAction {\n    List,\n    Add {\n        username: String,\n        admin: bool,\n    },\n    Reset {\n        username: String,\n    },\n    Grant {\n        username: String,\n        project_id: String,\n        role: String,\n    },\n    Revoke {\n        username: String,\n        project_id: String,\n    },\n    SetRole {\n        username: String,\n        admin: bool,\n    },\n}\n\nlet tail = 1;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enum_variant_changes_are_staged_and_other_changes_skipped() {
        let root = repo("enum-changes");
        let base = "#[derive(Debug, Clone, PartialEq, Eq)]\npub enum UserAction {\n    List,\n    Add { username: String },\n    Reset { username: String },\n}\n\nlet tail = 1;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "#[derive(Debug, Clone, PartialEq, Eq)]\npub enum UserAction {\n    List,\n    Add {\n        username: String,\n        admin: bool,\n    },\n    Reset {\n        username: String,\n    },\n}\n\nlet tail = 2;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();
        let expected = "#[derive(Debug, Clone, PartialEq, Eq)]\npub enum UserAction {\n    List,\n    Add {\n        username: String,\n        admin: bool,\n    },\n    Reset {\n        username: String,\n    },\n}\n\nlet tail = 1;\n";

        assert_eq!(stage_all(&root, worktree), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn multiline_import_replacement_at_end_is_fully_staged() {
        let root = repo("multiline-import-eof");
        let base = "pub mod validation;\n\npub use framework::*;\npub use registry::{DOCUMENTED_NAMES, dispatch, metadata, operation_schema, tool_schema};\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "pub mod validation;\n\npub use framework::*;\npub use registry::{\n    DOCUMENTED_NAMES, OperationSchema, dispatch, metadata, operation_schema, tool_schema,\n};\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn multiline_import_replacement_in_middle_keeps_following_lines() {
        let root = repo("multiline-import-middle");
        let base = "use a::{X};\nlet x = 1;\nfn tail() {}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "use a::{\n    X,\n    Y,\n};\nlet x = 1;\nfn tail() {}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn collapsed_import_replacement_is_fully_staged() {
        let root = repo("collapsed-import");
        let base = "use a::{\n    X,\n    Y,\n};\nlet x = 1;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "use a::{X, Y};\nlet x = 1;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn destructuring_addition_is_staged() {
        let root = repo("destructuring-addition");
        let base = "let {\n    projects,\n    activeProject,\n}: Props = $props();\n\nlet x = 1;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "let {\n    projects,\n    activeProject,\n    actor = $bindable(\"\"),\n}: Props = $props();\n\nlet x = 1;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let planned: Vec<(Group, Decision)> = groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, worktree);
                (group, decision)
            })
            .collect();
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), worktree);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn type_and_parameter_additions_are_staged() {
        let root = repo("type-parameter");
        let base =
            "type Props = {\n    client: string;\n};\n\nconst f = ({ client }: Props) => client;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "type Props = {\n    client: string;\n    actor: string;\n};\n\nconst f = ({ client, actor }: Props) => client;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let planned: Vec<(Group, Decision)> = groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, worktree);
                (group, decision)
            })
            .collect();
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), worktree);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_stages_deleted_call_argument_in_place() {
        let root = repo("call-argument");
        let base = "fn main() {\n    record_request(\n        &db,\n        &entry(\n            \"attachments_add\",\n            json!({\"title\": \"visible\"}),\n        ),\n        at(4, 1),\n    )\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let expected = "fn main() {\n    record_request(\n        &db,\n        &record(\n            \"attachments_add\",\n            json!({\"title\": \"visible\"}),\n        ),\n    )\n}\n";
        std::fs::write(root.join("a.rs"), expected).unwrap();

        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let planned: Vec<(Group, Decision)> = groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, expected);
                (group, decision)
            })
            .collect();
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), expected);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mixed_group_leaves_replacement_and_deletion_unstaged() {
        let root = repo("mixed-group");
        let base = "fn main() {\n    if a > b {\n        let x = 1;\n    }\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn main() {\n    if a < b {\n    }\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let planned: Vec<(Group, Decision)> = groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, worktree);
                (group, decision)
            })
            .collect();
        apply(&root, &planned).unwrap();

        let index = staged(&root, "a.rs");
        assert_eq!(index, base);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn collapsed_call_is_not_a_deletion() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -2,3 +2 @@\n-    let mut query = QueryBuilder::<Sqlite>::new(\n-        \"SELECT created_at FROM activity\",\n-    );\n+    let mut query = QueryBuilder::<Sqlite>::new(activity_columns());\n";
        let decision = decide(&group(diff), "");
        assert_eq!(decision.removed, [false, false, false]);
        assert_eq!(decision.added, [false]);
    }

    #[test]
    fn apply_leaves_collapsed_call_untouched() {
        let root = repo("collapsed-call");
        let base = "fn build() {\n    let mut query = QueryBuilder::<Sqlite>::new(\n        \"SELECT created_at, source, client, op, entity FROM activity WHERE 1 = 1\",\n    );\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn build() {\n    let mut query = QueryBuilder::<Sqlite>::new(activity_columns());\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let planned: Vec<(Group, Decision)> = groups(&diff)
            .unwrap()
            .into_iter()
            .filter_map(|group| {
                let decision = decide(&group, worktree);
                decision.any().then_some((group, decision))
            })
            .collect();
        assert!(planned.is_empty());
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), base);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejected_replacement_keeps_the_old_line() {
        let root = repo("rejected-replacement");
        let base = "fn main() {\n    if a > b {\n        let x = 1;\n    }\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn main() {\n    if a < b {\n        let x = 2;\n    }\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let planned: Vec<(Group, Decision)> = groups(&diff)
            .unwrap()
            .into_iter()
            .filter_map(|group| {
                let decision = decide(&group, worktree);
                decision.any().then_some((group, decision))
            })
            .collect();
        assert!(planned.is_empty());
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), base);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn groups_keep_carriage_returns() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\r\n+new\r\n";
        let parsed = group(diff);
        assert_eq!(parsed.removed, ["old\r"]);
        assert_eq!(parsed.added, ["new\r"]);
    }

    #[test]
    fn char_changes_refuses_huge_lines() {
        let left = "a".repeat(3000);
        let right = "b".repeat(3000);
        assert!(char_changes(&left, &right).is_none());
        assert!(!pair_is(&left, &right, field_char));
    }

    #[test]
    fn build_content_keeps_raw_bytes_and_crlf() {
        let edit = FileEdit::default();
        assert_eq!(build_content(b"", &edit), Vec::<u8>::new());
        assert_eq!(build_content(b"no-newline", &edit), b"no-newline");
        let raw = b"caf\xe9\r\nnext\n";
        assert_eq!(build_content(raw, &edit), raw);

        let mut replace = FileEdit::default();
        replace.remove.insert(1);
        replace.replace.insert(1, "new\r".to_string());
        assert_eq!(
            build_content(b"old\r\nkeep\r\n", &replace),
            b"new\r\nkeep\r\n"
        );
    }

    #[test]
    fn apply_reports_missing_index_entry() {
        let root = repo("missing-entry");
        let group = Group {
            file: "missing.rs".to_string(),
            old_start: 1,
            new_start: 1,
            removed: vec!["old".to_string()],
            added: Vec::new(),
            deleted: false,
        };
        let decision = Decision {
            removed: vec![true],
            added: Vec::new(),
        };
        let error = apply(&root, &[(group, decision)]).unwrap_err();
        assert!(
            error.to_string().contains("git ls-files --stage"),
            "{error}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
