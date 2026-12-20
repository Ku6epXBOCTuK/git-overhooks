use super::super::Tok;

fn is_ident_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

pub(super) fn tokenize(source: &str) -> Vec<Tok> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut line = 1usize;
    let mut index = 0;

    while index < chars.len() {
        let ch = chars[index];

        match ch {
            '\n' => {
                line += 1;
                index += 1;
            }
            c if c.is_whitespace() => index += 1,
            '/' if chars.get(index + 1) == Some(&'/') => {
                while index < chars.len() && chars[index] != '\n' {
                    index += 1;
                }
            }
            '/' if chars.get(index + 1) == Some(&'*') => {
                // NOTE: Rust block comments nest, so they are counted, not
                // searched.
                let mut depth = 1usize;
                index += 2;

                while index < chars.len() && depth > 0 {
                    match (chars[index], chars.get(index + 1)) {
                        ('/', Some('*')) => {
                            depth += 1;
                            index += 2;
                        }
                        ('*', Some('/')) => {
                            depth -= 1;
                            index += 2;
                        }
                        (_, _) => {
                            if chars[index] == '\n' {
                                line += 1;
                            }

                            index += 1;
                        }
                    }
                }
            }
            '"' => {
                let (text, end, end_line) = double_quoted(&chars, index, line);
                tokens.push(Tok::Str { text, line });
                line = end_line;
                index = end;
            }
            '\'' => {
                index = apostrophe(&chars, index);
            }
            _ if raw_string_start(&chars, index).is_some() => {
                let (content, hashes) = raw_string_start(&chars, index).unwrap_or((index, 0));
                let (text, end, end_line) = raw_quoted(&chars, content, line, hashes);
                tokens.push(Tok::Str { text, line });
                line = end_line;
                index = end;
            }
            c if is_ident_char(c) => {
                // NOTE: r#ident is a raw identifier, the # belongs to it.
                if c == 'r' && chars.get(index + 1) == Some(&'#') {
                    index += 2;
                }

                let start = index;

                while index < chars.len() && is_ident_char(chars[index]) {
                    index += 1;
                }

                tokens.push(Tok::Ident {
                    text: chars[start..index].iter().collect(),
                    line,
                });
            }
            other => {
                tokens.push(Tok::Punct(other));
                index += 1;
            }
        }
    }

    tokens
}

fn raw_string_start(chars: &[char], index: usize) -> Option<(usize, usize)> {
    let mut cursor = index;

    if chars.get(cursor) == Some(&'b') {
        cursor += 1;
    }

    if chars.get(cursor) != Some(&'r') {
        return None;
    }

    cursor += 1;

    let hashes_start = cursor;

    while chars.get(cursor) == Some(&'#') {
        cursor += 1;
    }

    if chars.get(cursor) != Some(&'"') {
        return None;
    }

    Some((cursor + 1, cursor - hashes_start))
}

fn double_quoted(chars: &[char], start: usize, start_line: usize) -> (String, usize, usize) {
    let mut text = String::new();
    let mut line = start_line;
    let mut cursor = start + 1;

    while cursor < chars.len() {
        let ch = chars[cursor];

        match ch {
            '\\' => {
                text.push(ch);
                cursor += 1;

                if cursor < chars.len() {
                    if chars[cursor] == '\n' {
                        line += 1;
                    }

                    text.push(chars[cursor]);
                    cursor += 1;
                }
            }
            '"' => {
                cursor += 1;
                break;
            }
            c => {
                if c == '\n' {
                    line += 1;
                }

                text.push(c);
                cursor += 1;
            }
        }
    }

    (text, cursor, line)
}

fn raw_quoted(
    chars: &[char],
    content: usize,
    start_line: usize,
    hashes: usize,
) -> (String, usize, usize) {
    let mut text = String::new();
    let mut line = start_line;
    let mut cursor = content;

    while cursor < chars.len() {
        let ch = chars[cursor];

        if ch == '"'
            && (cursor + 1..cursor + 1 + hashes).all(|offset| chars.get(offset) == Some(&'#'))
        {
            cursor += 1 + hashes;
            break;
        }

        if ch == '\n' {
            line += 1;
        }

        text.push(ch);
        cursor += 1;
    }

    (text, cursor, line)
}

/// NOTE: 'x' and '\n' are char literals and are consumed whole; everything else
/// starting with an apostrophe is a lifetime and only the quote is dropped.
fn apostrophe(chars: &[char], start: usize) -> usize {
    if chars.get(start + 1) == Some(&'\\') {
        let mut cursor = start + 1;

        while cursor < chars.len() {
            if chars[cursor] == '\\' {
                cursor += 2;
                continue;
            }

            cursor += 1;

            if chars.get(cursor - 1) == Some(&'\'') {
                break;
            }
        }

        return cursor;
    }

    if chars.get(start + 2) == Some(&'\'') {
        return start + 3;
    }

    start + 1
}
