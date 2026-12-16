use super::{
    CellKind, FileSyntax, Signature, SignatureKind, SignatureMode, SyntaxLine, build_lines,
    code_lines, mark_calls, scan_signature,
};

const NON_CALL_KEYWORDS: &[&str] = &[
    "if", "while", "for", "match", "return", "in", "as", "where", "let", "else", "loop", "mut",
];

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

struct SignatureStart {
    name: String,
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

fn char_literal_len(chars: &[char], at: usize) -> Option<usize> {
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

fn lex_lines(lines: &[String]) -> Vec<Vec<CellKind>> {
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
                    if !previous_is_ident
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
                    if ch == '"' {
                        cells[index] = CellKind::String;
                        state = LexState::Quoted {
                            quote: '"',
                            escaped: false,
                            raw_hashes: None,
                        };
                        index += 1;
                        continue;
                    }
                    if ch == '\'' {
                        if let Some(length) = char_literal_len(&chars, index) {
                            for cell in &mut cells[index..index + length] {
                                *cell = CellKind::String;
                            }
                            index += length;
                        } else {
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

fn strip_visibility(mut text: &str) -> &str {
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

fn is_destructuring_binding(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("let ") else {
        return false;
    };
    let pattern = rest.split('=').next().unwrap_or(rest).trim();
    pattern.starts_with('(') || pattern.contains('{')
}

fn is_declaration(line: &str) -> bool {
    let text = strip_visibility(line.trim_start());
    if text.starts_with("mod ") {
        return !text.contains('{') && text.contains(';');
    }
    if text.starts_with("use ") || text.starts_with("extern crate ") {
        return true;
    }
    if text.starts_with("struct ")
        || text.starts_with("enum ")
        || text.starts_with("union ")
        || (text.starts_with("type ") && text.contains('='))
    {
        return true;
    }
    is_destructuring_binding(text)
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

fn mark_whole(lines: &mut [SyntaxLine], code: &[String], start: usize) -> usize {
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
        if closed || (braces.is_none() && text.ends_with(';')) {
            return index;
        }
        index += 1;
        if index >= lines.len() {
            return lines.len().saturating_sub(1);
        }
    }
}

fn identifier_prefix(token: &str) -> String {
    token
        .chars()
        .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
        .collect()
}

fn is_fn_prefix(token: &str) -> bool {
    matches!(
        token,
        "pub" | "async" | "unsafe" | "const" | "extern" | "default"
    ) || token.starts_with("pub(")
}

fn signature_start(code: &[String], start: usize) -> Option<SignatureStart> {
    let text = code[start].trim();
    let tokens: Vec<&str> = text.split_whitespace().collect();
    for (index, token) in tokens.iter().enumerate() {
        if *token != "fn" {
            continue;
        }
        if !tokens[..index].iter().all(|token| is_fn_prefix(token)) {
            continue;
        }
        let name = tokens
            .get(index + 1)
            .map(|token| identifier_prefix(token))
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        return Some(SignatureStart { name });
    }
    None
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

pub(crate) fn parse(source: &str) -> FileSyntax {
    let lines_text: Vec<String> = source.lines().map(str::to_string).collect();
    let cells = lex_lines(&lines_text);
    let code = code_lines(&lines_text, &cells);
    let mut lines = build_lines(lines_text, cells);
    mark_calls(&mut lines, &code, NON_CALL_KEYWORDS);
    let mut refs = vec![None; lines.len()];
    let mut signatures = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let trimmed = code[index].trim();
        if trimmed.is_empty() {
            index += 1;
            continue;
        }
        if is_declaration(trimmed) {
            refs[index] = Some(DeclRef::Whole);
            let last = mark_whole(&mut lines, &code, index);
            index = last + 1;
            continue;
        }
        if let Some(start) = signature_start(&code, index) {
            let signature = signatures.len();
            signatures.push(Signature {
                name: start.name,
                kind: SignatureKind::Fn,
                decl_line: index,
            });
            refs[index] = Some(DeclRef::Signature(signature));
            let last = scan_signature(&mut lines, &code, index, signature, SignatureMode::Block);
            index = last + 1;
            continue;
        }
        index += 1;
    }
    associate_attributes(&mut lines, &code, &refs);
    FileSyntax { lines, signatures }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declaration_lines(source: &str) -> Vec<bool> {
        parse(source)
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
    fn scanner_ignores_delimiters_in_raw_strings_and_comments() {
        let source = "fn label() -> &'static str {\n    // }\n    r#\"{\"#\n}\n";
        assert_eq!(declaration_lines(source), vec![true, false, false, false]);
    }
}
