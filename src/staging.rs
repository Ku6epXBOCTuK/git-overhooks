use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::{
    error::AppError,
    git_util::{git, git_bytes, git_error, git_stdin},
    syntax::{self, SyntaxModel},
};

#[derive(Debug, Clone)]
pub struct Group {
    pub file: String,
    pub old_start: usize,
    pub new_start: usize,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Edit {
    Remove { line: usize },
    Replace { line: usize, text: String },
    Insert { after: usize, text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Decision {
    edits: Vec<Edit>,
}

impl Decision {
    fn from_lines(
        group: &Group,
        removed: &[bool],
        added: &[bool],
        old_to_new: &[Option<usize>],
        new_to_old: &[Option<usize>],
    ) -> Self {
        let mut edits = Vec::new();
        for (index, take) in removed.iter().copied().enumerate() {
            if !take {
                continue;
            }
            let line = group.old_start + index;
            match old_to_new.get(index).copied().flatten() {
                Some(new_index) => {
                    if added.get(new_index).copied().unwrap_or(false)
                        && let Some(text) = group.added.get(new_index)
                    {
                        edits.push(Edit::Replace {
                            line,
                            text: text.clone(),
                        });
                    }
                }
                None => edits.push(Edit::Remove { line }),
            }
        }
        let fallback = if group.removed.is_empty() {
            group.old_start
        } else {
            group.old_start.saturating_sub(1)
        };
        for (index, text) in group.added.iter().enumerate() {
            if !added.get(index).copied().unwrap_or(false)
                || new_to_old.get(index).copied().flatten().is_some()
            {
                continue;
            }
            let after = (0..index)
                .rev()
                .find_map(|previous| {
                    new_to_old
                        .get(previous)
                        .copied()
                        .flatten()
                        .map(|position| group.old_start + position)
                })
                .unwrap_or(fallback);
            edits.push(Edit::Insert {
                after,
                text: text.clone(),
            });
        }
        Self { edits }
    }

    pub fn any(&self) -> bool {
        !self.edits.is_empty()
    }

    pub fn removes(&self) -> bool {
        self.edits
            .iter()
            .any(|edit| !matches!(edit, Edit::Insert { .. }))
    }

    pub fn adds(&self) -> bool {
        self.edits
            .iter()
            .any(|edit| !matches!(edit, Edit::Remove { .. }))
    }

    fn apply_to(&self, edit: &mut FileEdit) {
        for operation in &self.edits {
            match operation {
                Edit::Remove { line } => {
                    edit.remove.insert(*line);
                }
                Edit::Replace { line, text } => {
                    edit.remove.insert(*line);
                    edit.replace.insert(*line, text.clone());
                }
                Edit::Insert { after, text } => {
                    edit.insert.entry(*after).or_default().push(text.clone());
                }
            }
        }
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

fn declaration_kind(line: &str) -> Option<DeclarationKind> {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Script,
}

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
pub enum FilePolicy {
    Syntax(Language),
    Heuristics,
    WholeFile,
    Review,
}

impl FilePolicy {
    pub fn from_path(file: &str) -> Self {
        let path = Path::new(file);
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if is_whole_file(name) {
            return Self::WholeFile;
        }
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match extension.as_str() {
            "rs" => Self::Syntax(Language::Rust),
            "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" => Self::Syntax(Language::Script),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellKind {
    Code,
    String,
    Comment,
}

#[derive(Debug, Clone)]
struct SyntaxLine {
    text: String,
    cells: Vec<CellKind>,
    mechanical: Vec<bool>,
    signature: Option<usize>,
    whole: bool,
    paren_depth: usize,
    call_start: bool,
    call_end: bool,
}

impl SyntaxLine {
    fn has_mechanical(&self) -> bool {
        self.mechanical.iter().any(|value| *value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SignatureKind {
    Fn,
    Function,
    Arrow,
}

#[derive(Debug, Clone)]
struct Signature {
    name: String,
    kind: SignatureKind,
    decl_line: usize,
}

#[derive(Debug, Clone)]
pub struct FileSyntax {
    lines: Vec<SyntaxLine>,
    signatures: Vec<Signature>,
}

#[derive(Debug, Clone)]
pub struct SourcePair {
    pub old: FileSyntax,
    pub new: FileSyntax,
    models: Option<(SyntaxModel, SyntaxModel)>,
}

impl SourcePair {
    pub fn parse(old: &str, new: &str, file: &str, language: Language) -> Self {
        let models = syntax::parse(old, language, file).zip(syntax::parse(new, language, file));
        Self {
            old: FileSyntax::parse(old, language),
            new: FileSyntax::parse(new, language),
            models,
        }
    }

    pub fn parse_heuristics(old: &str, new: &str) -> Self {
        Self {
            old: FileSyntax::parse_heuristics(old),
            new: FileSyntax::parse_heuristics(new),
            models: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum DeclRef {
    Whole,
    Signature(usize),
}

enum LexState {
    Normal,
    BlockComment(usize),
    Quoted {
        quote: char,
        escaped: bool,
        raw_hashes: Option<usize>,
    },
}

fn raw_string_prefix(chars: &[char], at: usize) -> Option<(usize, usize)> {
    let mut position = at;
    if chars.get(position) == Some(&'b') && chars.get(position + 1) == Some(&'r') {
        position += 2;
    } else if chars.get(position) == Some(&'r') {
        position += 1;
    } else {
        return None;
    }
    let mut hashes = 0usize;
    while chars.get(position) == Some(&'#') {
        hashes += 1;
        position += 1;
    }
    (chars.get(position) == Some(&'"')).then_some((position + 1 - at, hashes))
}

fn rust_char_literal_len(chars: &[char], at: usize) -> Option<usize> {
    let mut position = at + 1;
    if chars.get(position) == Some(&'\\') {
        position += 2;
        if chars.get(position.saturating_sub(1)) == Some(&'u') && chars.get(position) == Some(&'{')
        {
            while position < chars.len() && chars[position] != '}' {
                position += 1;
            }
            position += 1;
        }
    } else {
        position += 1;
    }
    (chars.get(position) == Some(&'\'')).then_some(position + 1 - at)
}

fn lex_lines(lines: &[String], language: Option<Language>) -> Vec<Vec<CellKind>> {
    let mut state = LexState::Normal;
    let mut result = Vec::with_capacity(lines.len());
    for line in lines {
        let chars: Vec<char> = line.chars().collect();
        let mut cells = vec![CellKind::Code; chars.len()];
        let mut index = 0;
        while index < chars.len() {
            match &mut state {
                LexState::BlockComment(depth) => {
                    cells[index] = CellKind::Comment;
                    if chars[index] == '/' && chars.get(index + 1) == Some(&'*') {
                        *depth += 1;
                        if let Some(cell) = cells.get_mut(index + 1) {
                            *cell = CellKind::Comment;
                        }
                        index += 2;
                        continue;
                    }
                    if chars[index] == '*' && chars.get(index + 1) == Some(&'/') {
                        *depth -= 1;
                        if let Some(cell) = cells.get_mut(index + 1) {
                            *cell = CellKind::Comment;
                        }
                        index += 2;
                        if *depth == 0 {
                            state = LexState::Normal;
                        }
                        continue;
                    }
                    index += 1;
                }
                LexState::Quoted {
                    quote,
                    escaped,
                    raw_hashes,
                } => {
                    cells[index] = CellKind::String;
                    if let Some(hashes) = *raw_hashes {
                        if chars[index] == '"' {
                            let closed =
                                (1..=hashes).all(|offset| chars.get(index + offset) == Some(&'#'));
                            if closed {
                                for offset in 1..=hashes {
                                    if let Some(cell) = cells.get_mut(index + offset) {
                                        *cell = CellKind::String;
                                    }
                                }
                                index += hashes + 1;
                                state = LexState::Normal;
                                continue;
                            }
                        }
                        index += 1;
                    } else if *escaped {
                        *escaped = false;
                        index += 1;
                    } else if chars[index] == '\\' {
                        *escaped = true;
                        index += 1;
                    } else if chars[index] == *quote {
                        index += 1;
                        state = LexState::Normal;
                    } else {
                        index += 1;
                    }
                }
                LexState::Normal => {
                    let ch = chars[index];
                    if ch == '/' && chars.get(index + 1) == Some(&'/') {
                        for cell in &mut cells[index..] {
                            *cell = CellKind::Comment;
                        }
                        break;
                    }
                    if ch == '/' && chars.get(index + 1) == Some(&'*') {
                        cells[index] = CellKind::Comment;
                        cells[index + 1] = CellKind::Comment;
                        state = LexState::BlockComment(1);
                        index += 2;
                        continue;
                    }
                    let previous_is_ident = index > 0
                        && (chars[index - 1].is_alphanumeric() || chars[index - 1] == '_');
                    if language == Some(Language::Rust)
                        && !previous_is_ident
                        && let Some((prefix_len, hashes)) = raw_string_prefix(&chars, index)
                    {
                        for cell in &mut cells[index..index + prefix_len] {
                            *cell = CellKind::String;
                        }
                        state = LexState::Quoted {
                            quote: '"',
                            escaped: false,
                            raw_hashes: Some(hashes),
                        };
                        index += prefix_len;
                        continue;
                    }
                    if ch == '"' || (ch == '`' && language != Some(Language::Rust)) {
                        cells[index] = CellKind::String;
                        state = LexState::Quoted {
                            quote: ch,
                            escaped: false,
                            raw_hashes: None,
                        };
                        index += 1;
                        continue;
                    }
                    if ch == '\'' {
                        if language == Some(Language::Rust) {
                            if let Some(length) = rust_char_literal_len(&chars, index) {
                                for cell in &mut cells[index..index + length] {
                                    *cell = CellKind::String;
                                }
                                index += length;
                            } else {
                                index += 1;
                            }
                        } else {
                            cells[index] = CellKind::String;
                            state = LexState::Quoted {
                                quote: '\'',
                                escaped: false,
                                raw_hashes: None,
                            };
                            index += 1;
                        }
                        continue;
                    }
                    index += 1;
                }
            }
        }
        if let LexState::Quoted { escaped, .. } = &mut state {
            *escaped = false;
        }
        result.push(cells);
    }
    result
}

fn code_lines(lines: &[String], cells: &[Vec<CellKind>]) -> Vec<String> {
    lines
        .iter()
        .zip(cells)
        .map(|(line, cells)| {
            line.chars()
                .zip(cells)
                .map(|(ch, cell)| if *cell == CellKind::Code { ch } else { ' ' })
                .collect()
        })
        .collect()
}

fn attribute_end(lines: &[String], start: usize) -> Option<usize> {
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

fn mark_whole(
    lines: &mut [SyntaxLine],
    code: &[String],
    start: usize,
    kind: DeclarationKind,
) -> usize {
    let mut braces: Option<usize> = None;
    let mut index = start;
    loop {
        let line = &mut lines[index];
        line.whole = true;
        line.mechanical.fill(true);
        let text = code[index].trim();
        let mut closed = false;
        for ch in text.chars() {
            match ch {
                '{' => braces = Some(braces.unwrap_or(0) + 1),
                '}' => {
                    if let Some(depth) = braces {
                        if depth == 1 {
                            closed = true;
                            break;
                        }
                        braces = Some(depth - 1);
                    }
                }
                _ => {}
            }
        }
        if closed
            || (braces.is_none()
                && (text.ends_with(';')
                    || (kind == DeclarationKind::Import && text.contains(" from "))))
        {
            return index;
        }
        index += 1;
        if index >= lines.len() {
            return lines.len().saturating_sub(1);
        }
    }
}

#[derive(Debug, Clone)]
struct SignatureStart {
    name: String,
    kind: SignatureKind,
}

fn identifier_prefix(token: &str) -> String {
    token
        .chars()
        .take_while(|ch| ch.is_alphanumeric() || *ch == '_' || *ch == '$')
        .collect()
}

fn is_fn_prefix_token(token: &str) -> bool {
    matches!(
        token,
        "pub" | "async" | "unsafe" | "const" | "extern" | "default" | "export" | "declare"
    ) || token.starts_with("pub(")
}

fn arrow_start(code: &[String], start: usize) -> Option<String> {
    let text = code[start].trim();
    let stripped = strip_visibility(text);
    let rest = ["const ", "let ", "var "]
        .iter()
        .find_map(|prefix| stripped.strip_prefix(prefix))?;
    let name_len = rest
        .find(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '$'))
        .unwrap_or(rest.len());
    let name = &rest[..name_len];
    if name.is_empty() {
        return None;
    }
    let equal = rest[name_len..].find('=')? + name_len;
    let after = rest[equal + 1..].trim_start();
    let after = after
        .strip_prefix("async ")
        .map(str::trim_start)
        .unwrap_or(after);
    if !after.starts_with('(') {
        return None;
    }
    let line = &code[start];
    let text_start = line.find(text)?;
    let paren_start = text_start + (text.len() - after.len());

    let mut depth = 0isize;
    let mut close = None;
    for (line_index, source) in code.iter().enumerate().skip(start) {
        let chars: Vec<char> = source.chars().collect();
        let begin = if line_index == start { paren_start } else { 0 };
        for (char_index, ch) in chars.iter().enumerate().skip(begin) {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth <= 0 {
                        close = Some((line_index, char_index));
                        break;
                    }
                }
                _ => {}
            }
        }
        if close.is_some() {
            break;
        }
    }
    let (mut line_index, mut char_index) = close?;
    let mut chars: Vec<char> = code[line_index].chars().collect();
    char_index += 1;
    loop {
        if char_index >= chars.len() {
            line_index += 1;
            if line_index >= code.len() {
                return None;
            }
            chars = code[line_index].chars().collect();
            char_index = 0;
            continue;
        }
        let ch = chars[char_index];
        if ch.is_whitespace() {
            char_index += 1;
            continue;
        }
        if ch == '=' && chars.get(char_index + 1) == Some(&'>') {
            return Some(name.to_string());
        }
        if matches!(ch, ';' | '{' | '}' | '=') {
            return None;
        }
        char_index += 1;
    }
}

fn signature_start(code: &[String], start: usize) -> Option<SignatureStart> {
    let text = code[start].trim();
    let tokens: Vec<&str> = text.split_whitespace().collect();
    for (index, token) in tokens.iter().enumerate() {
        let kind = match *token {
            "fn" => SignatureKind::Fn,
            "function" => SignatureKind::Function,
            _ => continue,
        };
        if !tokens[..index]
            .iter()
            .all(|token| is_fn_prefix_token(token))
        {
            continue;
        }
        let name = tokens
            .get(index + 1)
            .map(|token| identifier_prefix(token))
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        return Some(SignatureStart { name, kind });
    }
    arrow_start(code, start).map(|name| SignatureStart {
        name,
        kind: SignatureKind::Arrow,
    })
}

fn scan_signature(
    lines: &mut [SyntaxLine],
    code: &[String],
    start: usize,
    signature: usize,
    arrow: bool,
) -> usize {
    let mut paren = 0isize;
    let mut bracket = 0isize;
    let mut line_index = start;
    loop {
        let chars: Vec<char> = lines[line_index].text.chars().collect();
        let code_chars: Vec<char> = code[line_index].chars().collect();
        let mut ended = false;
        let mut char_index = 0;
        while char_index < chars.len() {
            let is_code = lines[line_index]
                .cells
                .get(char_index)
                .is_none_or(|cell| *cell == CellKind::Code);
            let ch = code_chars.get(char_index).copied().unwrap_or(' ');
            lines[line_index].mechanical[char_index] = true;
            if is_code {
                if arrow
                    && paren <= 0
                    && bracket <= 0
                    && ch == '='
                    && code_chars.get(char_index + 1) == Some(&'>')
                {
                    if let Some(value) = lines[line_index].mechanical.get_mut(char_index + 1) {
                        *value = true;
                    }
                    ended = true;
                    break;
                }
                match ch {
                    '(' => paren += 1,
                    ')' => paren -= 1,
                    '[' => bracket += 1,
                    ']' => bracket -= 1,
                    '{' if paren <= 0 && bracket <= 0 && !arrow => {
                        ended = true;
                        break;
                    }
                    ';' if paren <= 0 && bracket <= 0 && !arrow => {
                        ended = true;
                        break;
                    }
                    _ => {}
                }
            }
            char_index += 1;
        }
        lines[line_index].signature = Some(signature);
        if ended {
            return line_index;
        }
        line_index += 1;
        if line_index >= lines.len() {
            return lines.len().saturating_sub(1);
        }
    }
}

fn associate_attributes(lines: &mut [SyntaxLine], code: &[String], refs: &[Option<DeclRef>]) {
    let mut index = 0;
    while index < lines.len() {
        let Some(mut end) = attribute_end(code, index) else {
            index += 1;
            continue;
        };
        let begin = index;
        loop {
            let mut next = end;
            while next < lines.len() && code[next].trim().is_empty() {
                next += 1;
            }
            if next < lines.len()
                && let Some(next_end) = attribute_end(code, next)
            {
                end = next_end;
                continue;
            }
            if next < lines.len()
                && let Some(target) = refs[next]
            {
                for line in &mut lines[begin..end] {
                    line.mechanical.fill(true);
                    match target {
                        DeclRef::Whole => line.whole = true,
                        DeclRef::Signature(signature) => line.signature = Some(signature),
                    }
                }
            }
            break;
        }
        index = end;
    }
}

fn paren_opens_call(chars: &[char], at: usize) -> bool {
    let mut position = at;
    while position > 0 && chars[position - 1].is_whitespace() {
        position -= 1;
    }
    if position == 0 {
        return false;
    }
    let previous = chars[position - 1];
    if previous.is_alphanumeric() || matches!(previous, '_' | '$') {
        let end = position;
        let mut start = position;
        while start > 0
            && (chars[start - 1].is_alphanumeric() || matches!(chars[start - 1], '_' | '$'))
        {
            start -= 1;
        }
        let word: String = chars[start..end].iter().collect();
        return !matches!(
            word.as_str(),
            "if" | "while"
                | "for"
                | "match"
                | "return"
                | "in"
                | "as"
                | "where"
                | "let"
                | "else"
                | "loop"
                | "mut"
        );
    }
    matches!(previous, ')' | ']' | '>' | '!' | '?')
}

fn mark_calls(lines: &mut [SyntaxLine], code: &[String]) {
    let mut stack: Vec<bool> = Vec::new();
    for (index, line) in lines.iter_mut().enumerate() {
        line.paren_depth = stack.len();
        line.call_start = stack.iter().any(|call| *call);
        let chars: Vec<char> = code[index].chars().collect();
        for (at, ch) in chars.iter().enumerate() {
            match ch {
                '(' => stack.push(paren_opens_call(&chars, at)),
                ')' => {
                    stack.pop();
                }
                _ => {}
            }
        }
        line.call_end = stack.iter().any(|call| *call);
    }
}

impl FileSyntax {
    pub fn parse(source: &str, language: Language) -> Self {
        Self::parse_with_language(source, Some(language))
    }

    pub fn parse_heuristics(source: &str) -> Self {
        Self::parse_with_language(source, None)
    }

    fn parse_with_language(source: &str, language: Option<Language>) -> Self {
        let lines_text: Vec<String> = source.lines().map(str::to_string).collect();
        let cells = lex_lines(&lines_text, language);
        let code = code_lines(&lines_text, &cells);
        let mut lines: Vec<SyntaxLine> = lines_text
            .into_iter()
            .zip(cells)
            .map(|(text, cells)| {
                let length = text.chars().count();
                SyntaxLine {
                    text,
                    cells,
                    mechanical: vec![false; length],
                    signature: None,
                    whole: false,
                    paren_depth: 0,
                    call_start: false,
                    call_end: false,
                }
            })
            .collect();
        mark_calls(&mut lines, &code);
        let mut refs = vec![None; lines.len()];
        let mut signatures = Vec::new();
        let mut index = 0;
        while index < lines.len() {
            let trimmed = code[index].trim();
            if trimmed.is_empty() {
                index += 1;
                continue;
            }
            if let Some(kind) = declaration_kind(trimmed) {
                refs[index] = Some(DeclRef::Whole);
                let last = mark_whole(&mut lines, &code, index, kind);
                index = last + 1;
                continue;
            }
            if let Some(start) = signature_start(&code, index) {
                let signature = signatures.len();
                let arrow = start.kind == SignatureKind::Arrow;
                signatures.push(Signature {
                    name: start.name,
                    kind: start.kind,
                    decl_line: index,
                });
                refs[index] = Some(DeclRef::Signature(signature));
                let last = scan_signature(&mut lines, &code, index, signature, arrow);
                index = last + 1;
                continue;
            }
            index += 1;
        }
        associate_attributes(&mut lines, &code, &refs);
        Self { lines, signatures }
    }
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

fn inside_call(line: &SyntaxLine, index: usize) -> bool {
    let mut depth = line.paren_depth as isize;
    for (at, ch) in line.text.chars().take(index).enumerate() {
        if line.cells.get(at) != Some(&CellKind::Code) {
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
    }
    depth > 0
}

fn inside_string(line: &SyntaxLine, index: usize) -> bool {
    line.cells.get(index) == Some(&CellKind::String)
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

fn field_char(line: &SyntaxLine, index: usize, ch: char) -> bool {
    if ch == '.' {
        return true;
    }
    if ch.is_ascii_digit() {
        return digit_in_identifier(&line.text, index) || inside_string(line, index);
    }
    ch.is_alphanumeric() || matches!(ch, '_' | '$')
}

fn argument_char(line: &SyntaxLine, index: usize, ch: char) -> bool {
    if ch.is_ascii_digit() {
        return digit_in_identifier(&line.text, index)
            || inside_call(line, index)
            || inside_string(line, index);
    }
    if ch.is_alphanumeric() || matches!(ch, '_' | '$') {
        return inside_call(line, index);
    }
    if ch == '(' {
        return true;
    }
    matches!(
        ch,
        '.' | ',' | '\'' | '"' | '`' | ':' | '#' | '@' | '/' | ' ' | '&' | '(' | ')' | '[' | ']'
    ) && inside_call(line, index)
}

fn argument_line(line: &SyntaxLine) -> bool {
    !line.text.trim().is_empty()
        && line
            .text
            .chars()
            .enumerate()
            .all(|(at, ch)| argument_char(line, at, ch))
}

fn pair_accepts(old: &SyntaxLine, new: &SyntaxLine, mechanical: bool) -> bool {
    char_changes(&old.text, &new.text).is_some_and(|changes| {
        changes.into_iter().all(|change| {
            let removed_ok = change.removed.is_none_or(|(at, ch)| {
                (mechanical && old.mechanical.get(at).copied().unwrap_or(false))
                    || argument_char(old, at, ch)
                    || field_char(old, at, ch)
            });
            let added_ok = change.added.is_none_or(|(at, ch)| {
                (mechanical && new.mechanical.get(at).copied().unwrap_or(false))
                    || argument_char(new, at, ch)
                    || field_char(new, at, ch)
            });
            removed_ok && added_ok
        })
    })
}

fn line_similarity(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.trim().chars().collect();
    let right: Vec<char> = right.trim().chars().collect();
    if left.is_empty() || right.is_empty() {
        return 0;
    }
    if left == right {
        return 1000;
    }
    let longest = left.len().max(right.len());
    if left.len().saturating_mul(right.len()) > MAX_LCS_CELLS {
        return 0;
    }
    let mut dp = vec![0usize; right.len() + 1];
    for &a in &left {
        let mut diagonal = 0;
        for j in 1..=right.len() {
            let previous = dp[j];
            if a == right[j - 1] {
                dp[j] = diagonal + 1;
            } else if dp[j - 1] > dp[j] {
                dp[j] = dp[j - 1];
            }
            diagonal = previous;
        }
    }
    let common = dp[right.len()];
    if common * 10 < longest * 3 {
        0
    } else {
        common * 1000 / longest
    }
}

fn align_lines(old: &[String], new: &[String]) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    let rows = old.len();
    let columns = new.len();
    let mut weights = vec![vec![0usize; columns]; rows];
    let mut score = vec![vec![0usize; columns + 1]; rows + 1];
    for row in 0..rows {
        for column in 0..columns {
            let weight = line_similarity(&old[row], &new[column]);
            weights[row][column] = weight;
            let mut best = score[row][column + 1].max(score[row + 1][column]);
            if weight > 0 {
                best = best.max(score[row][column] + weight);
            }
            score[row + 1][column + 1] = best;
        }
    }
    let mut old_to_new = vec![None; rows];
    let mut new_to_old = vec![None; columns];
    let mut row = rows;
    let mut column = columns;
    while row > 0 || column > 0 {
        if row > 0
            && column > 0
            && weights[row - 1][column - 1] > 0
            && score[row][column] == score[row - 1][column - 1] + weights[row - 1][column - 1]
        {
            old_to_new[row - 1] = Some(column - 1);
            new_to_old[column - 1] = Some(row - 1);
            row -= 1;
            column -= 1;
        } else if row > 0 && score[row][column] == score[row - 1][column] {
            row -= 1;
        } else {
            column -= 1;
        }
    }
    let leftover_old: Vec<usize> = (0..rows)
        .filter(|index| old_to_new[*index].is_none())
        .collect();
    let leftover_new: Vec<usize> = (0..columns)
        .filter(|index| new_to_old[*index].is_none())
        .collect();
    if leftover_old.len() == leftover_new.len() {
        for (old_index, new_index) in leftover_old.into_iter().zip(leftover_new) {
            old_to_new[old_index] = Some(new_index);
            new_to_old[new_index] = Some(old_index);
        }
    }
    (old_to_new, new_to_old)
}

fn signature_matches(
    old: &FileSyntax,
    old_line: &SyntaxLine,
    new: &FileSyntax,
    new_line: &SyntaxLine,
) -> bool {
    let (Some(old_index), Some(new_index)) = (old_line.signature, new_line.signature) else {
        return false;
    };
    let Some(old_signature) = old.signatures.get(old_index) else {
        return false;
    };
    let Some(new_signature) = new.signatures.get(new_index) else {
        return false;
    };
    old_signature.name == new_signature.name && old_signature.kind == new_signature.kind
}

fn structured_decision(group: &Group, removed: Vec<bool>, added: Vec<bool>) -> Decision {
    let (old_to_new, new_to_old) = align_lines(&group.removed, &group.added);
    Decision::from_lines(group, &removed, &added, &old_to_new, &new_to_old)
}

pub fn decide(group: &Group, source: &SourcePair) -> Decision {
    if let Some((old_model, new_model)) = &source.models
        && let Some((removed, added)) = syntax::classify(
            group.old_start,
            group.new_start,
            &group.removed,
            &group.added,
            old_model,
            new_model,
        )
    {
        return structured_decision(group, removed, added);
    }
    decide_heuristics(group, source)
}

fn decide_heuristics(group: &Group, source: &SourcePair) -> Decision {
    let anchor_index = if group.removed.is_empty() {
        group.old_start.checked_sub(1)
    } else if group.old_start > 0 {
        Some(group.old_start + group.removed.len() - 2)
    } else {
        None
    };
    let anchor_call = anchor_index
        .and_then(|index| source.old.lines.get(index))
        .is_some_and(|line| line.call_end);
    let (old_to_new, new_to_old) = align_lines(&group.removed, &group.added);
    let mut open_call = false;
    let mut group_call = false;
    let mut added = Vec::with_capacity(group.added.len());
    for (index, text) in group.added.iter().enumerate() {
        let new_index = (group.new_start + index).saturating_sub(1);
        if text.trim().is_empty() {
            added.push(true);
            continue;
        }
        let Some(new_line) = source.new.lines.get(new_index) else {
            added.push(false);
            continue;
        };
        if new_line.whole {
            added.push(true);
            continue;
        }
        if new_line.signature.is_some() && new_line.has_mechanical() {
            let accepted = if let Some(old_position) = new_to_old[index]
                && let Some(old_line) = source.old.lines.get(
                    group
                        .old_start
                        .saturating_add(old_position)
                        .saturating_sub(1),
                ) {
                if signature_matches(&source.old, old_line, &source.new, new_line) {
                    pair_accepts(old_line, new_line, true)
                } else {
                    pair_accepts(old_line, new_line, false)
                }
            } else if let Some(new_signature) = new_line
                .signature
                .and_then(|signature| source.new.signatures.get(signature))
            {
                new_signature.decl_line != new_index
                    && anchor_index
                        .and_then(|anchor| source.old.lines.get(anchor))
                        .is_some_and(|old_line| {
                            signature_matches(&source.old, old_line, &source.new, new_line)
                        })
            } else {
                false
            };
            added.push(accepted);
            continue;
        }
        if let Some(old_position) = new_to_old[index]
            && let Some(old_line) = source.old.lines.get(
                group
                    .old_start
                    .saturating_add(old_position)
                    .saturating_sub(1),
            )
        {
            let mut accepted = pair_accepts(old_line, new_line, false);
            if !accepted && group_call && old_line.text.trim() == new_line.text.trim() {
                accepted = true;
            }
            if accepted {
                if new_line.call_start || new_line.call_end {
                    group_call = true;
                }
                open_call = new_line.call_end;
            }
            added.push(accepted);
            continue;
        }
        let continuation = new_line.call_start && argument_line(new_line);
        let in_existing_call = open_call || (group.removed.is_empty() && anchor_call);
        if continuation && in_existing_call {
            group_call = true;
            open_call = new_line.call_end;
            added.push(true);
            continue;
        }
        added.push(false);
    }

    // NOTE: a group with added lines is a replacement; its removed lines are not deletions.
    let whole_replacement = !group.added.is_empty()
        && group.removed.len() != group.added.len()
        && added.iter().all(|take| *take);
    let removed: Vec<bool> = group
        .removed
        .iter()
        .enumerate()
        .map(|(index, old)| {
            group.added.is_empty()
                || old.trim().is_empty()
                || whole_replacement
                || old_to_new[index].is_some_and(|new_index| added[new_index])
        })
        .collect();

    Decision::from_lines(group, &removed, &added, &old_to_new, &new_to_old)
}

#[derive(Default)]
struct FileEdit {
    remove: BTreeSet<usize>,
    replace: BTreeMap<usize, String>,
    insert: BTreeMap<usize, Vec<String>>,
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

pub fn apply(root: &Path, accepted: &[(Group, Decision)]) -> Result<(), AppError> {
    if accepted.is_empty() {
        return Ok(());
    }

    let mut files: BTreeMap<&str, FileEdit> = BTreeMap::new();
    for (group, decision) in accepted {
        let edit = files.entry(&group.file).or_default();
        decision.apply_to(edit);
    }

    for (file, edit) in files {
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
    use std::process::Command;

    use super::*;

    #[test]
    fn file_policy_routes_manifests_sources_markup_and_text() {
        for file in [
            "Cargo.toml",
            "Cargo.lock",
            "package.json",
            "pnpm-lock.yaml",
            "nested/package.json",
            "uv.lock",
            "go.mod",
        ] {
            assert_eq!(FilePolicy::from_path(file), FilePolicy::WholeFile, "{file}");
        }
        assert_eq!(
            FilePolicy::from_path("src/lib.rs"),
            FilePolicy::Syntax(Language::Rust)
        );
        assert_eq!(
            FilePolicy::from_path("web/app.ts"),
            FilePolicy::Syntax(Language::Script)
        );
        assert_eq!(
            FilePolicy::from_path("web/App.svelte"),
            FilePolicy::Heuristics
        );
        assert_eq!(
            FilePolicy::from_path("web/index.html"),
            FilePolicy::Heuristics
        );
        assert_eq!(
            FilePolicy::from_path("web/style.css"),
            FilePolicy::Heuristics
        );
        assert_eq!(FilePolicy::from_path("README.md"), FilePolicy::Review);
        assert_eq!(FilePolicy::from_path("config.toml"), FilePolicy::Review);
    }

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

    fn declaration_lines(source: &str) -> Vec<bool> {
        declaration_lines_with(source, Language::Rust)
    }

    fn declaration_lines_with(source: &str, language: Language) -> Vec<bool> {
        FileSyntax::parse(source, language)
            .lines
            .iter()
            .map(|line| !line.mechanical.is_empty() && line.mechanical.iter().all(|value| *value))
            .collect()
    }

    fn stage_text(source: &str, decision: &Decision) -> String {
        let mut edit = FileEdit::default();
        decision.apply_to(&mut edit);
        String::from_utf8(build_content(source.as_bytes(), &edit)).unwrap()
    }

    fn verdict_text(old: &str, new: &str) -> String {
        let old_source = format!("{old}\n");
        let new_source = format!("{new}\n");
        let pair = SourcePair::parse(&old_source, &new_source, "a.rs", Language::Rust);
        let parsed_group = group(&replacement(old, new));
        let decision = decide(&parsed_group, &pair);
        stage_text(&old_source, &decision)
    }

    fn planned(root: &Path, worktree: &str) -> Vec<(Group, Decision)> {
        let indexed = String::from_utf8(git_bytes(root, &["show", ":a.rs"]).unwrap()).unwrap();
        let pair = SourcePair::parse(&indexed, worktree, "a.rs", Language::Rust);
        let diff = git_bytes(root, &["diff", "--unified=0", "--no-color"]).unwrap();
        groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, &pair);
                (group, decision)
            })
            .collect()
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
        assert_eq!(verdict_text("if a > b {", "if a < b {"), "if a > b {\n");
    }

    #[test]
    fn pure_deletion_is_staged() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +0,0 @@\n-if a > b {\n";
        let old = "if a > b {\n";
        let pair = SourcePair::parse(old, "", "a.rs", Language::Rust);
        let parsed_group = group(diff);
        let decision = decide(&parsed_group, &pair);
        assert_eq!(stage_text(old, &decision), "");
    }

    #[test]
    fn argument_replacement_is_staged() {
        assert_eq!(verdict_text("foo(a, b);", "foo(a, c);"), "foo(a, c);\n");
        assert_eq!(verdict_text("&entry(", "&record("), "&record(\n");
    }

    #[test]
    fn field_replacement_is_staged() {
        assert_eq!(
            verdict_text("let x = entity.field1;", "let x = entity.field2.field1;"),
            "let x = entity.field2.field1;\n"
        );
    }

    #[test]
    fn blank_addition_is_staged() {
        let old = "fn a() {}\nfn b() {}\n";
        let new = "fn a() {}\n\nfn b() {}\n";
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1,0 +2 @@\n+\n";
        let pair = SourcePair::parse(old, new, "a.rs", Language::Rust);
        let parsed_group = group(diff);
        let decision = decide(&parsed_group, &pair);
        assert_eq!(stage_text(old, &decision), new);
    }

    #[test]
    fn blank_replacement_in_mixed_group_is_staged() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n-\n-if a > b {\n+if a < b {\n";
        let old = "\nif a > b {\n";
        let pair = SourcePair::parse(old, "if a < b {\n", "a.rs", Language::Rust);
        let parsed_group = group(diff);
        let decision = decide(&parsed_group, &pair);
        assert_eq!(stage_text(old, &decision), "if a > b {\n");
    }

    #[test]
    fn pure_addition_is_skipped() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -0,0 +1 @@\n+let x = 1;\n";
        let pair = SourcePair::parse("", "let x = 1;\n", "a.rs", Language::Rust);
        let parsed_group = group(diff);
        let decision = decide(&parsed_group, &pair);
        assert_eq!(stage_text("", &decision), "");
    }

    #[test]
    fn import_addition_is_staged() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -0,0 +2 @@\n+    new::{ b ( c ) },\n";
        let source = "use crate::{\n    new::{ b ( c ) },\n    keep,\n};\n";
        let pair = SourcePair::parse("", source, "a.rs", Language::Rust);
        let parsed_group = group(diff);
        let decision = decide(&parsed_group, &pair);
        assert_eq!(stage_text("", &decision), "    new::{ b ( c ) },\n");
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

        let planned = planned(&root, worktree);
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

        let planned = planned(&root, worktree);
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), worktree);

        let _ = std::fs::remove_dir_all(&root);
    }

    fn stage_all(root: &Path, worktree: &str) -> String {
        let planned = planned(root, worktree);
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

        let planned = planned(&root, worktree);
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), worktree);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_let_else_access_check_stays_unstaged_while_signature_change_is_staged() {
        let root = repo("new-let-else");
        let base = "async fn delete_attachment(mut sql: impl Sql, id: &AttachmentId) -> Result<Attachment> {\n    let mut conn = sql.conn().await?;\n    let row = row_by_id(&mut *conn, id).await?;\n    Ok(row)\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "async fn delete_attachment(\n    mut sql: impl Sql,\n    caller: &crate::Caller,\n    id: &AttachmentId,\n) -> Result<Attachment> {\n    let mut conn = sql.conn().await?;\n    let Some(project) = crate::access::resolve::project_of_attachment(&mut conn, id).await? else {\n        return Err(DomainError::AttachmentNotFound(id.to_string()).into());\n    };\n    let _write = caller.write(&project)?;\n    let row = row_by_id(&mut *conn, id).await?;\n    Ok(row)\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();
        let expected = "async fn delete_attachment(\n    mut sql: impl Sql,\n    caller: &crate::Caller,\n    id: &AttachmentId,\n) -> Result<Attachment> {\n    let mut conn = sql.conn().await?;\n    let row = row_by_id(&mut *conn, id).await?;\n    Ok(row)\n}\n";

        assert_eq!(stage_all(&root, worktree), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn private_function_signature_does_not_cover_preceding_code() {
        let root = repo("private-signature-span");
        let base = "async fn first() {\n    let tail = 1;\n}\n\nasync fn second() {\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "async fn first() {\n    let Some(project) = resolve().await else {\n        return Err(Error::NotFound);\n    };\n    let _write = caller.write(&project)?;\n    let tail = 1;\n}\n\nasync fn second() {\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), base);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn private_function_signature_change_is_staged_without_body_logic() {
        let root = repo("private-signature-change");
        let base = "async fn first() {\n    let tail = 1;\n}\n\nasync fn second(mut sql: impl Sql) -> Result<()> {\n    let mut conn = sql.conn().await?;\n    let tail = 1;\n    Ok(())\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "async fn first() {\n    let tail = 2;\n}\n\nasync fn second(\n    mut sql: impl Sql,\n    caller: &crate::Caller,\n) -> Result<()> {\n    let mut conn = sql.conn().await?;\n    let Some(project) = resolve().await else {\n        return Err(Error::NotFound);\n    };\n    let tail = 1;\n    Ok(())\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();
        let expected = "async fn first() {\n    let tail = 1;\n}\n\nasync fn second(\n    mut sql: impl Sql,\n    caller: &crate::Caller,\n) -> Result<()> {\n    let mut conn = sql.conn().await?;\n    let tail = 1;\n    Ok(())\n}\n";

        assert_eq!(stage_all(&root, worktree), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn existing_rust_destructuring_binding_change_is_staged() {
        let root = repo("rust-destructuring-binding");
        let base = "fn run() {\n    let (first, second) = pair();\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree =
            "fn run() {\n    let (first, second, third) = pair();\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_multiline_rust_destructuring_statement_is_not_partially_staged() {
        let root = repo("new-rust-destructuring");
        let base = "fn run() {\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn run() {\n    let Some(project) = resolve().await else {\n        return Err(Error::NotFound);\n    };\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), base);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ts_destructuring_logic_change_is_not_staged_and_binding_change_is_staged() {
        let root = repo("ts-destructuring");
        let base = "export function run() {\n\tconst { client } = props;\n\treturn client;\n}\n";
        std::fs::write(root.join("a.ts"), base).unwrap();
        git(&root, &["add", "a.ts"]);
        git(&root, &["commit", "-qm", "base"]);
        let stage = |worktree: &str| {
            let pair = SourcePair::parse(base, worktree, "a.ts", Language::Script);
            let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
            let accepted = groups(&diff)
                .unwrap()
                .into_iter()
                .map(|group| {
                    let decision = decide(&group, &pair);
                    (group, decision)
                })
                .filter(|(_, decision)| decision.any())
                .collect::<Vec<_>>();
            apply(&root, &accepted).unwrap();
            staged(&root, "a.ts")
        };
        let new_declaration = "export function run() {\n\tconst { client } = props;\n\tconst { actor } = build();\n\treturn client;\n}\n";
        std::fs::write(root.join("a.ts"), new_declaration).unwrap();
        assert_eq!(stage(new_declaration), base);

        let new_initializer =
            "export function run() {\n\tconst { client } = other();\n\treturn client;\n}\n";
        std::fs::write(root.join("a.ts"), new_initializer).unwrap();
        assert_eq!(stage(new_initializer), base);

        let new_binding =
            "export function run() {\n\tconst { client, actor } = props;\n\treturn client;\n}\n";
        std::fs::write(root.join("a.ts"), new_binding).unwrap();
        assert_eq!(stage(new_binding), new_binding);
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

        let planned = planned(&root, worktree);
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

        let planned = planned(&root, expected);
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), expected);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn expanded_call_with_added_argument_is_staged() {
        let root = repo("expanded-call");
        let base = "async fn run() {\n    let outcome = restore_snapshot_offline(&source, &db_path, &dir.join(\"backups\"), at(4))\n        .await\n        .unwrap();\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "async fn run() {\n    let outcome = restore_snapshot_offline(\n        &source,\n        &db_path,\n        &dir.join(\"backups\"),\n        at(4),\n        &crate::test_support::admin_grant(),\n    )\n        .await\n        .unwrap();\n    let tail = 2;\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();
        let expected = "async fn run() {\n    let outcome = restore_snapshot_offline(\n        &source,\n        &db_path,\n        &dir.join(\"backups\"),\n        at(4),\n        &crate::test_support::admin_grant(),\n    )\n        .await\n        .unwrap();\n    let tail = 1;\n}\n";

        assert_eq!(stage_all(&root, worktree), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn expanded_call_inside_assert_macro_is_staged() {
        let root = repo("macro-expanded-call");
        let base = "async fn run() {\n    assert!(\n        search_request_log(&db, &RequestLogFilter::default(), limit, offset)\n            .await\n            .is_err()\n    );\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "async fn run() {\n    assert!(\n        search_request_log(\n            &db,\n            &crate::test_support::admin_grant(),\n            &RequestLogFilter::default(),\n            limit,\n            offset\n        )\n        .await\n        .is_err()\n    );\n    let tail = 2;\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();
        let expected = "async fn run() {\n    assert!(\n        search_request_log(\n            &db,\n            &crate::test_support::admin_grant(),\n            &RequestLogFilter::default(),\n            limit,\n            offset\n        )\n        .await\n        .is_err()\n    );\n    let tail = 1;\n}\n";

        assert_eq!(stage_all(&root, worktree), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn logic_change_inside_assert_macro_is_not_staged() {
        let root = repo("macro-logic-change");
        let base = "async fn run() {\n    assert!(\n        !check(&db)\n            .await\n    );\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "async fn run() {\n    assert!(\n        check(&db)\n            .await\n    );\n    let tail = 2;\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), base);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn multiline_macro_body_change_is_not_staged() {
        let root = repo("multiline-macro");
        let base = "fn run() {\n    log!(\n        first,\n    );\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn run() {\n    log!(\n        first,\n        second,\n    );\n    let tail = 2;\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), base);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reindented_call_chain_with_added_argument_is_staged() {
        let root = repo("reindented-call-chain");
        let base = "async fn run() {\n    let outcome = restore_snapshot_offline(&source, &db_path, &dir.join(\"backups\"), at(4))\n            .await\n            .unwrap();\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "async fn run() {\n    let outcome = restore_snapshot_offline(\n            &source,\n            &db_path,\n            &dir.join(\"backups\"),\n            at(4),\n            &crate::test_support::admin_grant(),\n        )\n        .await\n        .unwrap();\n    let tail = 2;\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();
        let expected = "async fn run() {\n    let outcome = restore_snapshot_offline(\n            &source,\n            &db_path,\n            &dir.join(\"backups\"),\n            at(4),\n            &crate::test_support::admin_grant(),\n        )\n        .await\n        .unwrap();\n    let tail = 1;\n}\n";

        assert_eq!(stage_all(&root, worktree), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn inserted_multiline_call_argument_is_staged() {
        let root = repo("inserted-call-argument");
        let base = "fn run() {\n    restore_snapshot_offline(\n        &source,\n        &db_path,\n        at(4),\n    );\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn run() {\n    restore_snapshot_offline(\n        &source,\n        &db_path,\n        at(4),\n        &crate::test_support::admin_grant(),\n    );\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn inserted_call_argument_with_array_literal_is_staged() {
        let root = repo("inserted-array-argument");
        let base =
            "fn run() {\n    create_document(\n        &db,\n        \"Guide\",\n    );\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn run() {\n    create_document(\n        &db,\n        &caller(&[\"log\"]),\n        \"Guide\",\n    );\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_multiline_call_is_not_staged() {
        let root = repo("new-multiline-call");
        let base = "fn run() {\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn run() {\n    restore_snapshot_offline(\n        &source,\n        &db_path,\n        at(4),\n    );\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), base);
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

        let planned = planned(&root, worktree);
        apply(&root, &planned).unwrap();

        let index = staged(&root, "a.rs");
        assert_eq!(index, base);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn collapsed_call_argument_is_staged() {
        let diff = "diff --git a/a.rs b/a.rs\nindex 1111111..2222222 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -2,3 +2 @@\n-    let mut query = QueryBuilder::<Sqlite>::new(\n-        \"SELECT created_at FROM activity\",\n-    );\n+    let mut query = QueryBuilder::<Sqlite>::new(activity_columns());\n";
        let old = "fn build() {\n    let mut query = QueryBuilder::<Sqlite>::new(\n        \"SELECT created_at FROM activity\",\n    );\n}\n";
        let new = "fn build() {\n    let mut query = QueryBuilder::<Sqlite>::new(activity_columns());\n}\n";
        let pair = SourcePair::parse(old, new, "a.rs", Language::Rust);
        let parsed_group = group(diff);
        let decision = decide(&parsed_group, &pair);
        assert_eq!(stage_text(old, &decision), new);
    }

    #[test]
    fn apply_stages_collapsed_call_argument() {
        let root = repo("collapsed-call");
        let base = "fn build() {\n    let mut query = QueryBuilder::<Sqlite>::new(\n        \"SELECT created_at, source, client, op, entity FROM activity WHERE 1 = 1\",\n    );\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn build() {\n    let mut query = QueryBuilder::<Sqlite>::new(activity_columns());\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        let planned = planned(&root, worktree);
        apply(&root, &planned).unwrap();
        assert_eq!(staged(&root, "a.rs"), worktree);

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

        let planned: Vec<(Group, Decision)> = planned(&root, worktree)
            .into_iter()
            .filter(|(_, decision)| decision.any())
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
    fn multiline_function_signature_is_declared_and_body_is_not() {
        let source = "#[inline]\npub async fn load<T>(\n    input: &T,\n) -> Result<T>\nwhere\n    T: Clone,\n{\n    input.clone()\n}\n\nfn trait_method();\n";
        assert_eq!(
            declaration_lines(source),
            vec![
                true, true, true, true, true, true, true, false, false, false, true
            ]
        );
    }

    #[test]
    fn scanner_ignores_delimiters_in_strings_and_comments() {
        let script = "function route(path = \"{)\") {\n    do_work(path);\n}\n";
        assert_eq!(
            declaration_lines_with(script, Language::Script),
            vec![true, false, false]
        );
        let rust = "fn label() -> &'static str {\n    // }\n    r#\"{\"#\n}\n";
        assert_eq!(declaration_lines(rust), vec![true, false, false, false]);
    }

    #[test]
    fn signature_parameter_and_body_argument_are_staged_together() {
        let root = repo("signature-parameter");
        let base = "pub async fn read_attachment_file(\n    db: &Db,\n    media_dir: &Path,\n    id: &AttachmentId,\n) -> Result<AttachmentContents> {\n    if a > b {\n        read_stored(db, media_dir, id, false).await\n    }\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "pub async fn read_attachment_file(\n    db: &Db,\n    media_dir: &Path,\n    id: &AttachmentId,\n    scope: &ReadScope,\n) -> Result<AttachmentContents> {\n    if a < b {\n        read_stored(db, media_dir, id, false, scope).await\n    }\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();
        let expected = "pub async fn read_attachment_file(\n    db: &Db,\n    media_dir: &Path,\n    id: &AttachmentId,\n    scope: &ReadScope,\n) -> Result<AttachmentContents> {\n    if a > b {\n        read_stored(db, media_dir, id, false, scope).await\n    }\n}\n";

        assert_eq!(stage_all(&root, worktree), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn single_line_signature_change_is_staged_and_body_change_is_not() {
        let root = repo("single-line-signature");
        let base = "fn compute(a: u32) -> u32 { a + 1 }\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn compute(a: u32, b: u32) -> u32 { a + 1 }\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();
        assert_eq!(stage_all(&root, worktree), worktree);

        let mixed = "fn compute(a: u32, b: u32) -> u32 { a + 2 }\n";
        std::fs::write(root.join("a.rs"), mixed).unwrap();
        assert_eq!(stage_all(&root, mixed), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_function_after_trait_method_is_not_staged() {
        let root = repo("new-function-after-trait");
        let base = "trait T {\n    fn old();\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "trait T {\n    fn old();\n    fn new(\n        a: u32,\n    ) {\n        todo!();\n    }\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), base);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn arrow_parameter_addition_is_staged() {
        let root = repo("arrow-parameter");
        let base = "const read = (\n    client: string,\n) => client;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "const read = (\n    client: string,\n    role: string,\n) => client;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_arrow_function_is_not_staged() {
        let root = repo("new-arrow");
        let base = "const keep = 1;\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "const keep = 1;\nconst read = (\n    client: string,\n) => client;\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), base);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn char_changes_refuses_huge_lines() {
        let left = "a".repeat(3000);
        let right = "b".repeat(3000);
        assert!(char_changes(&left, &right).is_none());
        let old = FileSyntax::parse(&left, Language::Rust);
        let new = FileSyntax::parse(&right, Language::Rust);
        assert!(!pair_accepts(&old.lines[0], &new.lines[0], true));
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
    fn ast_stages_field_replacement_and_skips_logic_changes() {
        let root = repo("ast-field");
        let base = "fn run(entity: &Entity) {\n    let value = entity.field1;\n    if a > b {\n        use_value(value);\n    }\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn run(entity: &Entity) {\n    let value = entity.field2.field1;\n    if a < b {\n        use_value(value);\n    }\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();
        let expected = "fn run(entity: &Entity) {\n    let value = entity.field2.field1;\n    if a > b {\n        use_value(value);\n    }\n}\n";

        assert_eq!(stage_all(&root, worktree), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ast_skips_macro_body_and_statement_changes() {
        let root = repo("ast-macro");
        let base = "fn run() {\n    log!(first);\n    let tail = 1;\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn run() {\n    log!(first, second);\n    let tail = 2;\n    extra();\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), base);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ast_skips_deleted_statement() {
        let root = repo("ast-delete-logic");
        let base = "fn run() {\n    first();\n    second();\n}\n";
        std::fs::write(root.join("a.rs"), base).unwrap();
        git(&root, &["add", "a.rs"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "fn run() {\n    first();\n}\n";
        std::fs::write(root.join("a.rs"), worktree).unwrap();

        assert_eq!(stage_all(&root, worktree), base);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ast_script_stages_declarations_arguments_arrays_and_skips_conditions() {
        let root = repo("ast-ts");
        let base = "interface Props {\n\tclient: string;\n}\n\nexport function run(db: Db) {\n\tconst items = [1, 2];\n\tif (a > b) {\n\t\tload(db, items);\n\t}\n}\n";
        std::fs::write(root.join("a.ts"), base).unwrap();
        git(&root, &["add", "a.ts"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "import { helper } from \"./helper\";\n\ninterface Props {\n\tclient: string;\n\tactor: string;\n}\n\nexport function run(db: Db) {\n\tconst items = [1, 2, 3];\n\tif (a < b) {\n\t\tload(\n\t\t\tdb,\n\t\t\titems,\n\t\t\thelper(),\n\t\t);\n\t}\n}\n";
        std::fs::write(root.join("a.ts"), worktree).unwrap();
        let expected = "import { helper } from \"./helper\";\n\ninterface Props {\n\tclient: string;\n\tactor: string;\n}\n\nexport function run(db: Db) {\n\tconst items = [1, 2, 3];\n\tif (a > b) {\n\t\tload(\n\t\t\tdb,\n\t\t\titems,\n\t\t\thelper(),\n\t\t);\n\t}\n}\n";

        let indexed = base;
        let pair = SourcePair::parse(indexed, worktree, "a.ts", Language::Script);
        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let accepted = groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, &pair);
                (group, decision)
            })
            .filter(|(_, decision)| decision.any())
            .collect::<Vec<_>>();
        apply(&root, &accepted).unwrap();
        assert_eq!(staged(&root, "a.ts"), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ast_jsx_stages_attribute_addition() {
        let root = repo("ast-tsx");
        let base = "export function View({ title }: Props) {\n\treturn <button title={title}>run</button>;\n}\n";
        std::fs::write(root.join("a.tsx"), base).unwrap();
        git(&root, &["add", "a.tsx"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "export function View({ title }: Props) {\n\treturn <button title={title} disabled>run</button>;\n}\n";
        std::fs::write(root.join("a.tsx"), worktree).unwrap();
        let pair = SourcePair::parse(base, worktree, "a.tsx", Language::Script);
        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let accepted = groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, &pair);
                (group, decision)
            })
            .filter(|(_, decision)| decision.any())
            .collect::<Vec<_>>();
        apply(&root, &accepted).unwrap();
        assert_eq!(staged(&root, "a.tsx"), worktree);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ast_ts_arrow_and_destructuring_changes_are_staged() {
        let root = repo("ast-ts-arrow");
        let base = "type Props = {\n\tclient: string;\n};\n\nconst read = ({ client }: Props) => client;\n";
        std::fs::write(root.join("a.ts"), base).unwrap();
        git(&root, &["add", "a.ts"]);
        git(&root, &["commit", "-qm", "base"]);
        let worktree = "type Props = {\n\tclient: string;\n\tactor: string;\n};\n\nconst read = ({ client, actor }: Props) => client;\n";
        std::fs::write(root.join("a.ts"), worktree).unwrap();
        let pair = SourcePair::parse(base, worktree, "a.ts", Language::Script);
        let diff = git_bytes(&root, &["diff", "--unified=0", "--no-color"]).unwrap();
        let accepted = groups(&diff)
            .unwrap()
            .into_iter()
            .map(|group| {
                let decision = decide(&group, &pair);
                (group, decision)
            })
            .filter(|(_, decision)| decision.any())
            .collect::<Vec<_>>();
        apply(&root, &accepted).unwrap();
        assert_eq!(staged(&root, "a.ts"), worktree);
        let _ = std::fs::remove_dir_all(&root);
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
        };
        let decision = Decision::from_lines(&group, &[true], &[], &[None], &[]);
        assert!(decision.any());
        let error = apply(&root, &[(group, decision)]).unwrap_err();
        assert!(
            error.to_string().contains("git ls-files --stage"),
            "{error}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
