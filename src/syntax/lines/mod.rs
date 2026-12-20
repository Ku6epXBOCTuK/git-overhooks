pub(crate) mod rust;
pub(crate) mod script;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SignatureMode {
    Block,
    Arrow,
}

pub(super) fn comment_ranges(
    source: &str,
    lines: &[String],
    cells: &[Vec<CellKind>],
) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut line_start = 0usize;

    for (line, line_cells) in lines.iter().zip(cells) {
        let mut byte = line_start;
        let mut run_start: Option<usize> = None;

        for (ch, cell) in line.chars().zip(line_cells) {
            let is_comment = *cell == CellKind::Comment;

            if is_comment && run_start.is_none() {
                run_start = Some(byte);
            } else if !is_comment && let Some(start) = run_start.take() {
                ranges.push(start..byte);
            }

            byte += ch.len_utf8();
        }

        if let Some(start) = run_start {
            ranges.push(start..byte);
        }

        let next = source[line_start..]
            .find('\n')
            .map_or(source.len(), |offset| line_start + offset + 1);
        line_start = next;
    }

    ranges
}

pub(super) fn code_lines(lines: &[String], cells: &[Vec<CellKind>]) -> Vec<String> {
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

pub(super) fn build_lines(lines_text: Vec<String>, cells: Vec<Vec<CellKind>>) -> Vec<SyntaxLine> {
    lines_text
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
        .collect()
}

pub(super) fn mark_calls(lines: &mut [SyntaxLine], code: &[String], non_call: &[&str]) {
    let mut stack: Vec<bool> = Vec::new();

    for (index, line) in lines.iter_mut().enumerate() {
        line.paren_depth = stack.len();
        line.call_start = stack.iter().any(|call| *call);
        let chars: Vec<char> = code[index].chars().collect();

        for (at, ch) in chars.iter().enumerate() {
            match ch {
                '(' => stack.push(paren_opens_call(&chars, at, non_call)),
                ')' => {
                    stack.pop();
                }
                _ => {}
            }
        }

        line.call_end = stack.iter().any(|call| *call);
    }
}

fn paren_opens_call(chars: &[char], at: usize, non_call: &[&str]) -> bool {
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
        return !non_call.contains(&word.as_str());
    }

    matches!(previous, ')' | ']' | '>' | '!' | '?')
}

pub(super) fn scan_signature(
    lines: &mut [SyntaxLine],
    code: &[String],
    start: usize,
    signature: usize,
    mode: SignatureMode,
) -> usize {
    let arrow = mode == SignatureMode::Arrow;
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
                    '{' | ';' if paren <= 0 && bracket <= 0 && !arrow => {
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
