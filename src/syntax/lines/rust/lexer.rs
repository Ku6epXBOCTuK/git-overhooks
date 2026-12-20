use super::super::CellKind;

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

fn mark_comment(cells: &mut [CellKind], index: usize) {
    if let Some(cell) = cells.get_mut(index) {
        *cell = CellKind::Comment;
    }
}

fn raw_string_close(chars: &[char], index: usize, hashes: usize) -> Option<usize> {
    if chars[index] != '"' {
        return None;
    }

    let closed = (1..=hashes).all(|offset| chars.get(index + offset) == Some(&'#'));
    closed.then_some(index + hashes + 1)
}

struct RustLineLexer {
    state: LexState,
}

impl RustLineLexer {
    fn new() -> Self {
        Self {
            state: LexState::Normal,
        }
    }

    fn lex_line(&mut self, line: &str) -> Vec<CellKind> {
        let chars: Vec<char> = line.chars().collect();
        let mut cells = vec![CellKind::Code; chars.len()];
        let mut index = 0;

        while index < chars.len() {
            index = self.step(&chars, &mut cells, index);
        }

        if let LexState::Quoted { escaped, .. } = &mut self.state {
            *escaped = false;
        }

        cells
    }

    fn step(&mut self, chars: &[char], cells: &mut [CellKind], index: usize) -> usize {
        match &mut self.state {
            LexState::BlockComment(depth) => {
                cells[index] = CellKind::Comment;

                if chars[index] == '/' && chars.get(index + 1) == Some(&'*') {
                    *depth += 1;
                    mark_comment(cells, index + 1);
                    return index + 2;
                }

                if chars[index] == '*' && chars.get(index + 1) == Some(&'/') {
                    *depth -= 1;
                    mark_comment(cells, index + 1);

                    if *depth == 0 {
                        self.state = LexState::Normal;
                    }

                    return index + 2;
                }

                index + 1
            }
            LexState::Quoted {
                quote,
                escaped,
                raw_hashes,
            } => {
                cells[index] = CellKind::String;

                if let Some(hashes) = *raw_hashes {
                    if let Some(next) = raw_string_close(chars, index, hashes) {
                        for offset in 1..=hashes {
                            if let Some(cell) = cells.get_mut(index + offset) {
                                *cell = CellKind::String;
                            }
                        }

                        self.state = LexState::Normal;
                        return next;
                    }

                    index + 1
                } else if *escaped {
                    *escaped = false;
                    index + 1
                } else if chars[index] == '\\' {
                    *escaped = true;
                    index + 1
                } else if chars[index] == *quote {
                    self.state = LexState::Normal;
                    index + 1
                } else {
                    index + 1
                }
            }
            LexState::Normal => {
                let ch = chars[index];

                if ch == '/' && chars.get(index + 1) == Some(&'/') {
                    for cell in &mut cells[index..] {
                        *cell = CellKind::Comment;
                    }

                    return chars.len();
                }

                if ch == '/' && chars.get(index + 1) == Some(&'*') {
                    cells[index] = CellKind::Comment;
                    cells[index + 1] = CellKind::Comment;
                    self.state = LexState::BlockComment(1);
                    return index + 2;
                }

                let previous_is_ident =
                    index > 0 && (chars[index - 1].is_alphanumeric() || chars[index - 1] == '_');

                if !previous_is_ident
                    && let Some((prefix_len, hashes)) = raw_string_prefix(chars, index)
                {
                    for cell in &mut cells[index..index + prefix_len] {
                        *cell = CellKind::String;
                    }

                    self.state = LexState::Quoted {
                        quote: '"',
                        escaped: false,
                        raw_hashes: Some(hashes),
                    };
                    return index + prefix_len;
                }

                if ch == '"' {
                    cells[index] = CellKind::String;
                    self.state = LexState::Quoted {
                        quote: '"',
                        escaped: false,
                        raw_hashes: None,
                    };
                    return index + 1;
                }

                if ch == '\'' {
                    if let Some(length) = char_literal_len(chars, index) {
                        for cell in &mut cells[index..index + length] {
                            *cell = CellKind::String;
                        }

                        return index + length;
                    }

                    return index + 1;
                }

                index + 1
            }
        }
    }
}

pub(super) fn lex_lines(lines: &[String]) -> Vec<Vec<CellKind>> {
    let mut lexer = RustLineLexer::new();
    lines.iter().map(|line| lexer.lex_line(line)).collect()
}
