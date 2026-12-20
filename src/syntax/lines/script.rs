use super::{
    CellKind, FileSyntax, Signature, SignatureKind, SignatureMode, SyntaxLine, build_lines,
    code_lines, mark_calls, scan_signature,
};

const NON_CALL_KEYWORDS: &[&str] = &[
    "if", "while", "for", "return", "in", "else", "switch", "catch",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeclarationKind {
    Import,
    Item,
    Binding,
}

struct SignatureStart {
    name: String,
    kind: SignatureKind,
}

enum LexState {
    Normal,
    BlockComment,
    Quoted { quote: char, escaped: bool },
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
                LexState::BlockComment => {
                    cells[index] = CellKind::Comment;

                    if chars[index] == '*' && chars.get(index + 1) == Some(&'/') {
                        if let Some(cell) = cells.get_mut(index + 1) {
                            *cell = CellKind::Comment;
                        }

                        index += 2;
                        state = LexState::Normal;
                        continue;
                    }

                    index += 1;
                }
                LexState::Quoted { quote, escaped } => {
                    cells[index] = CellKind::String;

                    if *escaped {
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
                        state = LexState::BlockComment;
                        index += 2;
                        continue;
                    }

                    if matches!(ch, '"' | '\'' | '`') {
                        cells[index] = CellKind::String;
                        state = LexState::Quoted {
                            quote: ch,
                            escaped: false,
                        };
                        index += 1;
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

pub(in crate::syntax) fn comment_ranges(source: &str) -> Vec<std::ops::Range<usize>> {
    let lines_text: Vec<String> = source.lines().map(str::to_string).collect();
    let cells = lex_lines(&lines_text);
    super::comment_ranges(source, &lines_text, &cells)
}

fn strip_visibility(mut text: &str) -> &str {
    loop {
        if let Some(rest) = text.strip_prefix("export ") {
            text = rest;
        } else if let Some(rest) = text.strip_prefix("declare ") {
            text = rest;
        } else {
            return text;
        }
    }
}

fn declaration_kind(line: &str) -> Option<DeclarationKind> {
    let line = line.trim_start();
    let text = strip_visibility(line);

    if text.starts_with("import ")
        || (text.starts_with("const ") && text.contains("require("))
        || text.starts_with("require(")
        || (line.starts_with("export ") && line.contains(" from "))
    {
        return Some(DeclarationKind::Import);
    }

    if (text.starts_with("interface ") && text.contains('{'))
        || (text.starts_with("type ") && text.contains('='))
        || (text.starts_with("enum ") && text.contains('{'))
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

fn identifier_prefix(token: &str) -> String {
    token
        .chars()
        .take_while(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '$'))
        .collect()
}

fn arrow_start(code: &[String], start: usize) -> Option<String> {
    let text = code[start].trim();
    let stripped = strip_visibility(text);
    let rest = ["const ", "let ", "var "]
        .iter()
        .find_map(|prefix| stripped.strip_prefix(prefix))?;
    let name_len = rest
        .find(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '$')))
        .unwrap_or(rest.len());
    let name = &rest[..name_len];

    if name.is_empty() {
        return None;
    }

    let equal = rest[name_len..].find('=')? + name_len;
    let after = rest[equal + 1..].trim_start();
    let after = after.strip_prefix("async ").map_or(after, str::trim_start);

    if !after.starts_with('(') {
        return None;
    }

    let line = &code[start];
    let text_start = line.find(text)?;
    let paren_byte = text_start + (text.len() - after.len());
    let paren_start = line[..paren_byte].chars().count();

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
        if *token != "function" {
            continue;
        }

        if !tokens[..index]
            .iter()
            .all(|token| matches!(*token, "export" | "declare" | "async" | "default"))
        {
            continue;
        }

        let name = tokens
            .get(index + 1)
            .map_or_default(|token| identifier_prefix(token));

        if name.is_empty() {
            continue;
        }

        return Some(SignatureStart {
            name,
            kind: SignatureKind::Function,
        });
    }

    arrow_start(code, start).map(|name| SignatureStart {
        name,
        kind: SignatureKind::Arrow,
    })
}

pub(crate) fn parse_lines(lines: &[String]) -> FileSyntax {
    let lines_text = lines.to_vec();
    let cells = lex_lines(&lines_text);
    let code = code_lines(&lines_text, &cells);
    let mut lines = build_lines(lines_text, cells);
    mark_calls(&mut lines, &code, NON_CALL_KEYWORDS);
    let mut signatures = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        let trimmed = code[index].trim();

        if trimmed.is_empty() {
            index += 1;
            continue;
        }

        if let Some(kind) = declaration_kind(trimmed) {
            let last = mark_whole(&mut lines, &code, index, kind);
            index = last + 1;
            continue;
        }

        if let Some(start) = signature_start(&code, index) {
            let signature = signatures.len();
            let mode = if start.kind == SignatureKind::Arrow {
                SignatureMode::Arrow
            } else {
                SignatureMode::Block
            };
            signatures.push(Signature {
                name: start.name,
                kind: start.kind,
                decl_line: index,
            });
            let last = scan_signature(&mut lines, &code, index, signature, mode);
            index = last + 1;
            continue;
        }

        index += 1;
    }

    FileSyntax { lines, signatures }
}

pub(crate) fn parse(source: &str) -> FileSyntax {
    let lines: Vec<String> = source.lines().map(str::to_string).collect();
    parse_lines(&lines)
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
    fn scanner_ignores_delimiters_in_strings_and_comments() {
        let script = "function route(path = \"{)\") {\n    do_work(path);\n}\n";
        assert_eq!(declaration_lines(script), vec![true, false, false]);
    }
}
