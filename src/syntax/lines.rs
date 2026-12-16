#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceRules {
    Rust,
    JsTs,
    Markup,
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
pub(crate) enum CellKind {
    Code,
    String,
    Comment,
}

#[derive(Debug, Clone)]
pub(crate) struct SyntaxLine {
    pub(crate) text: String,
    pub(crate) cells: Vec<CellKind>,
    pub(crate) mechanical: Vec<bool>,
    pub(crate) signature: Option<usize>,
    pub(crate) whole: bool,
    pub(crate) paren_depth: usize,
    pub(crate) call_start: bool,
    pub(crate) call_end: bool,
}

impl SyntaxLine {
    pub(crate) fn has_mechanical(&self) -> bool {
        self.mechanical.iter().any(|value| *value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SignatureKind {
    Fn,
    Function,
    Arrow,
}

#[derive(Debug, Clone)]
pub(crate) struct Signature {
    pub(crate) name: String,
    pub(crate) kind: SignatureKind,
    pub(crate) decl_line: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct FileSyntax {
    pub(crate) lines: Vec<SyntaxLine>,
    pub(crate) signatures: Vec<Signature>,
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

fn lex_lines(lines: &[String], rules: SourceRules) -> Vec<Vec<CellKind>> {
    let rust = rules == SourceRules::Rust;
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
                    if rust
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
                    if ch == '"' || (ch == '`' && !rust) {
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
                        if rust {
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
    pub(crate) fn parse(source: &str, rules: SourceRules) -> Self {
        let lines_text: Vec<String> = source.lines().map(str::to_string).collect();
        let cells = lex_lines(&lines_text, rules);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn declaration_lines(source: &str) -> Vec<bool> {
        declaration_lines_with(source, SourceRules::Rust)
    }

    fn declaration_lines_with(source: &str, rules: SourceRules) -> Vec<bool> {
        FileSyntax::parse(source, rules)
            .lines
            .iter()
            .map(|line| !line.mechanical.is_empty() && line.mechanical.iter().all(|value| *value))
            .collect()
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
            declaration_lines_with(script, SourceRules::JsTs),
            vec![true, false, false]
        );
        let rust = "fn label() -> &'static str {\n    // }\n    r#\"{\"#\n}\n";
        assert_eq!(declaration_lines(rust), vec![true, false, false, false]);
    }
}
