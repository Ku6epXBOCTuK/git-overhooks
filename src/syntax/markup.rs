use super::MarkupKind;
use super::lines::script;
use super::lines::{CellKind, FileSyntax, Signature, build_lines, code_lines, mark_calls};

const NON_CALL_KEYWORDS: &[&str] = &["if", "for", "while"];

#[derive(Debug, Clone)]
pub(crate) struct MarkupSyntax {
    file: FileSyntax,
}

impl MarkupSyntax {
    pub(crate) fn file(&self) -> &FileSyntax {
        &self.file
    }
}

enum LexState {
    Normal,
    BlockComment,
    HtmlComment,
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
                LexState::HtmlComment => {
                    cells[index] = CellKind::Comment;

                    if chars[index] == '-'
                        && chars.get(index + 1) == Some(&'-')
                        && chars.get(index + 2) == Some(&'>')
                    {
                        for cell in cells.iter_mut().skip(index).take(3) {
                            *cell = CellKind::Comment;
                        }

                        index += 3;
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

                    if ch == '<'
                        && chars.get(index + 1) == Some(&'!')
                        && chars.get(index + 2) == Some(&'-')
                        && chars.get(index + 3) == Some(&'-')
                    {
                        for cell in cells.iter_mut().skip(index).take(4) {
                            *cell = CellKind::Comment;
                        }

                        index += 4;
                        state = LexState::HtmlComment;
                        continue;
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

fn script_ranges(lines: &[String]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        let lower = lines[index].to_ascii_lowercase();

        if !lower.trim_start().starts_with("<script") || lower.contains("</script>") {
            index += 1;
            continue;
        }

        let start = index + 1;
        let mut end = start;

        while end < lines.len() && !lines[end].to_ascii_lowercase().contains("</script>") {
            end += 1;
        }

        if start < end {
            ranges.push((start, end));
        }

        index = end.saturating_add(1);
    }

    ranges
}

fn parse_markup(lines: &[String]) -> FileSyntax {
    let cells = lex_lines(lines);
    let code = code_lines(lines, &cells);
    let mut model = build_lines(lines.to_vec(), cells);
    mark_calls(&mut model, &code, NON_CALL_KEYWORDS);
    FileSyntax {
        lines: model,
        signatures: Vec::new(),
    }
}

fn merge_script(file: &mut FileSyntax, lines: &[String], start: usize, end: usize) {
    let parsed = script::parse_lines(&lines[start..end]);
    let signature_base = file.signatures.len();

    for signature in parsed.signatures {
        file.signatures.push(Signature {
            decl_line: start + signature.decl_line,
            ..signature
        });
    }

    for (offset, mut line) in parsed.lines.into_iter().enumerate() {
        if let Some(local) = line.signature {
            line.signature = Some(signature_base + local);
        }

        file.lines[start + offset] = line;
    }
}

pub(crate) fn parse(source: &str, kind: MarkupKind) -> MarkupSyntax {
    let lines: Vec<String> = source.lines().map(str::to_string).collect();
    let mut file = parse_markup(&lines);

    if kind == MarkupKind::Component {
        for (start, end) in script_ranges(&lines) {
            merge_script(&mut file, &lines, start, end);
        }
    }

    MarkupSyntax { file }
}
