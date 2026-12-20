use super::{CommentToken, SourceLine, Span, StringStyle, TokenKind, source_lines};
use crate::comments::syntax::Syntax;

#[derive(Debug, Clone)]
enum State {
    Code,
    Raw {
        hashes: usize,
    },
    Triple {
        quote: char,
    },
    Backtick,
    LuaLong {
        level: usize,
    },
    Heredoc {
        tag: String,
    },
    YamlBlock {
        indent: usize,
    },
    BlockComment {
        start: usize,
        open: &'static str,
        close: &'static str,
    },
}

fn is_ident(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn advance(text: &str, index: usize) -> usize {
    let length = text[index..].chars().next().map_or(1, char::len_utf8);
    index + length
}

fn raw_start(text: &str, index: usize) -> Option<(usize, usize)> {
    if !text[index..].starts_with('r') {
        return None;
    }

    if text[..index].chars().next_back().is_some_and(is_ident) {
        return None;
    }

    let bytes = text.as_bytes();
    let mut hashes = 0;
    let mut cursor = index + 1;

    while cursor < bytes.len() && bytes[cursor] == b'#' {
        hashes += 1;
        cursor += 1;
    }

    if bytes.get(cursor) != Some(&b'"') {
        return None;
    }

    Some((hashes, cursor - index + 1))
}

fn lua_long_start(text: &str, index: usize) -> Option<usize> {
    if !text[index..].starts_with('[') {
        return None;
    }

    let bytes = text.as_bytes();
    let mut level = 0;
    let mut cursor = index + 1;

    while cursor < bytes.len() && bytes[cursor] == b'=' {
        level += 1;
        cursor += 1;
    }

    if bytes.get(cursor) != Some(&b'[') {
        return None;
    }

    Some(level)
}

fn heredoc_start(text: &str, index: usize) -> Option<(String, usize)> {
    let rest = &text[index..];

    if !rest.starts_with("<<") {
        return None;
    }

    let bytes = rest.as_bytes();
    let mut cursor = 2;

    if bytes.get(cursor) == Some(&b'<') {
        cursor += 1;
    }

    if matches!(bytes.get(cursor), Some(b'-' | b'~')) {
        cursor += 1;
    }

    if matches!(bytes.get(cursor), Some(b'\'' | b'"')) {
        cursor += 1;
    }

    let tag_start = cursor;
    let mut tag = String::new();

    while cursor < rest.len() {
        let Some(ch) = rest[cursor..].chars().next() else {
            break;
        };

        if !is_ident(ch) {
            break;
        }

        tag.push(ch);
        cursor += ch.len_utf8();
    }

    if cursor == tag_start {
        return None;
    }

    if matches!(bytes.get(cursor), Some(b'\'' | b'"')) {
        cursor += 1;
    }

    Some((tag, cursor))
}

fn yaml_block_indicator(text: &str) -> Option<usize> {
    let colon = text.rfind(':')?;
    let rest: String = text[colon + 1..]
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();

    let mut chars = rest.chars();
    let first = chars.next()?;

    if first != '|' && first != '>' {
        return None;
    }

    if !chars.all(|ch| ch.is_ascii_digit() || ch == '+' || ch == '-') {
        return None;
    }

    let indent = text.bytes().take_while(u8::is_ascii_whitespace).count();
    Some(indent)
}

fn line_string_end(text: &str, index: usize, quote: char) -> Option<usize> {
    let mut cursor = index + 1;

    while cursor < text.len() {
        let Some(ch) = text[cursor..].chars().next() else {
            break;
        };

        if ch == '\\' {
            cursor += 1;

            if cursor < text.len() {
                cursor = advance(text, cursor);
            }

            continue;
        }

        if ch == quote {
            return Some(cursor + ch.len_utf8());
        }

        cursor += ch.len_utf8();
    }

    None
}

fn line_marker_at(text: &str, index: usize, syntax: &Syntax) -> Option<&'static str> {
    let rest = &text[index..];
    let previous = text[..index].chars().next_back();

    syntax
        .line
        .iter()
        .copied()
        .filter(|marker| {
            rest.starts_with(marker)
                && (*marker == "//" || index == 0 || previous.is_some_and(char::is_whitespace))
        })
        .max_by_key(|marker| marker.len())
}

fn string_start(text: &str, index: usize, style: StringStyle) -> Option<(State, usize)> {
    match style {
        StringStyle::Raw => {
            raw_start(text, index).map(|(hashes, length)| (State::Raw { hashes }, index + length))
        }
        StringStyle::Triple => {
            if text[index..].starts_with("\"\"\"") {
                Some((State::Triple { quote: '"' }, index + 3))
            } else if text[index..].starts_with("'''") {
                Some((State::Triple { quote: '\'' }, index + 3))
            } else {
                None
            }
        }
        StringStyle::Backtick => {
            if text[index..].starts_with('`') {
                Some((State::Backtick, index + 1))
            } else {
                None
            }
        }
        StringStyle::LuaLong => {
            lua_long_start(text, index).map(|level| (State::LuaLong { level }, index + 2 + level))
        }
        StringStyle::Plain | StringStyle::Heredoc | StringStyle::YamlBlock => None,
    }
}

fn line_in_block_state(text: &str, state: &mut State) -> bool {
    match state {
        State::Heredoc { tag } => {
            if text.trim() == tag {
                *state = State::Code;
            }

            true
        }
        State::YamlBlock { indent } => {
            let indent = *indent;
            let trimmed = text.trim_start();

            if trimmed.is_empty() {
                return true;
            }

            let current = text.len() - trimmed.len();

            if current > indent {
                return true;
            }

            *state = State::Code;
            false
        }
        _ => false,
    }
}

fn scan_code(
    text: &str,
    line: &SourceLine,
    syntax: &Syntax,
    state: &mut State,
    tokens: &mut Vec<CommentToken>,
    index: usize,
) -> Option<usize> {
    if let Some((next_state, next_index)) = string_start(text, index, syntax.strings) {
        *state = next_state;
        return Some(next_index);
    }

    if syntax.strings == StringStyle::Heredoc
        && let Some((tag, _)) = heredoc_start(text, index)
    {
        *state = State::Heredoc { tag };
        return None;
    }

    if let Some(block) = syntax
        .blocks
        .iter()
        .find(|block| text[index..].starts_with(block.open))
    {
        *state = State::BlockComment {
            start: line.start + index,
            open: block.open,
            close: block.close,
        };
        return Some(index + block.open.len());
    }

    let ch = text[index..].chars().next()?;

    if ch == '"' || ch == '\'' {
        return line_string_end(text, index, ch);
    }

    if let Some(marker) = line_marker_at(text, index, syntax) {
        tokens.push(CommentToken {
            kind: TokenKind::Line,
            span: Span::new(line.start + index, line.text_end),
            open: marker,
            close: None,
        });
        return None;
    }

    Some(advance(text, index))
}

pub(crate) fn tokenize(source: &str, syntax: &Syntax) -> Vec<CommentToken> {
    let lines = source_lines(source);
    let mut tokens = Vec::new();
    let mut state = State::Code;

    for line in &lines {
        let text = line.text(source);

        if line_in_block_state(text, &mut state) {
            continue;
        }

        if matches!(state, State::Code)
            && syntax.strings == StringStyle::YamlBlock
            && !text.trim_start().starts_with('#')
            && let Some(indent) = yaml_block_indicator(text)
        {
            state = State::YamlBlock { indent };
            continue;
        }

        let mut index = 0;

        while index < text.len() {
            let current = state.clone();

            match current {
                State::Code => {
                    match scan_code(text, line, syntax, &mut state, &mut tokens, index) {
                        Some(next) => index = next,
                        None => break,
                    }
                }
                State::Raw { hashes } => {
                    if text[index..].starts_with('"') {
                        let mut cursor = index + 1;
                        let mut found = true;

                        for _ in 0..hashes {
                            if text.as_bytes().get(cursor) != Some(&b'#') {
                                found = false;
                                break;
                            }

                            cursor += 1;
                        }

                        if found {
                            state = State::Code;
                            index = cursor;
                            continue;
                        }
                    }

                    index = advance(text, index);
                }
                State::Triple { quote } => {
                    let marker = if quote == '"' { "\"\"\"" } else { "'''" };

                    if text[index..].starts_with(marker) {
                        state = State::Code;
                        index += 3;
                    } else {
                        index = advance(text, index);
                    }
                }
                State::Backtick => {
                    if text[index..].starts_with('\\') {
                        index += 1;

                        if index < text.len() {
                            index = advance(text, index);
                        }
                    } else if text[index..].starts_with('`') {
                        state = State::Code;
                        index += 1;
                    } else {
                        index = advance(text, index);
                    }
                }
                State::LuaLong { level } => {
                    let marker = format!("]{}]", "=".repeat(level));

                    if text[index..].starts_with(&marker) {
                        state = State::Code;
                        index += marker.len();
                    } else {
                        index = advance(text, index);
                    }
                }
                State::BlockComment { start, open, close } => {
                    if text[index..].starts_with(close) {
                        tokens.push(CommentToken {
                            kind: TokenKind::Block,
                            span: Span::new(start, line.start + index + close.len()),
                            open,
                            close: Some(close),
                        });
                        state = State::Code;
                        index += close.len();
                    } else {
                        index = advance(text, index);
                    }
                }
                State::Heredoc { .. } | State::YamlBlock { .. } => break,
            }
        }
    }

    tokens
}
