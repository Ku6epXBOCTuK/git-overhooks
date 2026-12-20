use goh_core::Language;

use super::{
    config::CommentConfig,
    lexer::Span,
    parser::{CommentBlock, CommentKind},
};

#[derive(Debug, Clone)]
pub(crate) struct Head {
    pub(crate) word: String,
    pub(crate) word_end: usize,
    pub(crate) zone_start: usize,
    pub(crate) zone_end: usize,
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

fn decoration_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();

    if text.starts_with("**") {
        return Some(2);
    }

    match bytes.first() {
        Some(b'*' | b'[') => Some(1),
        Some(b'-') => {
            if bytes.get(1).is_some_and(|byte| is_word_byte(*byte)) {
                None
            } else {
                Some(1)
            }
        }
        _ => {
            let digits = bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();

            if digits > 0 && bytes.get(digits) == Some(&b'.') {
                Some(digits + 1)
            } else {
                None
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    Line,
    Block,
}

fn parse_head(line: &str, layout: Layout) -> Option<Head> {
    let bytes = line.as_bytes();
    let mut index = 0;

    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }

    if layout == Layout::Block && bytes.get(index) == Some(&b'*') {
        index += 1;

        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
    }

    let mut zone_start = None;
    let mut closing = "";

    while let Some(len) = decoration_len(&line[index..]) {
        zone_start.get_or_insert(index);
        closing = match &line[index..index + len] {
            "**" => "**",
            "*" => "*",
            "[" => "]",
            _ => "",
        };
        index += len;

        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
    }

    if index >= bytes.len() {
        return None;
    }

    let word_start = index;
    let mut word_end = index;

    while word_end < bytes.len() && is_word_byte(bytes[word_end]) {
        word_end += 1;
    }

    let mut zone_end = word_end;

    if !closing.is_empty() && line[word_end..].starts_with(closing) {
        zone_end += closing.len();
    }

    Some(Head {
        word: line[word_start..word_end].to_string(),
        word_end,
        zone_start: zone_start.unwrap_or(word_start),
        zone_end,
    })
}

fn mark_truncated(line: &str, layout: Layout) -> String {
    let label_end = match parse_head(line, layout) {
        Some(head) if !head.word.is_empty() => {
            let mut end = head.word_end;

            if line[end..].starts_with(':') {
                end += 1;
            }

            end
        }
        _ => line.find(':').map_or(0, |index| index + 1),
    };

    format!("{} [cut]{}", &line[..label_end], &line[label_end..])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    NoKeyword,
    Normalized,
    Truncated { lines: usize, max: usize },
    NonAscii,
    DocNonAscii,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextEdit {
    pub(crate) span: Span,
    pub(crate) replacement: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Keyword {
    pub(crate) raw: String,
    pub(crate) canonical: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Outcome {
    pub(crate) actions: Vec<Action>,
    pub(crate) keyword: Option<Keyword>,
    pub(crate) edits: Vec<TextEdit>,
}

pub(crate) fn apply(block: &CommentBlock, config: &CommentConfig, language: Language) -> Outcome {
    if block.kind == CommentKind::RustDoc {
        let actions = if block.lines.iter().any(|line| !line.text.is_ascii()) {
            vec![Action::DocNonAscii]
        } else {
            Vec::new()
        };
        return Outcome {
            actions,
            keyword: None,
            edits: Vec::new(),
        };
    }

    let mut effective = block.lines.len();

    while effective > 1 && block.lines[effective - 1].text.trim().is_empty() {
        effective -= 1;
    }

    let layout = if block.is_block() {
        Layout::Block
    } else {
        Layout::Line
    };
    let mut actions = Vec::new();
    let mut edits = Vec::new();

    let head = block.lines[..effective]
        .iter()
        .position(|line| parse_head(&line.text, layout).is_some())
        .unwrap_or(0);

    let head_info = parse_head(&block.lines[head].text, layout);
    let original_head = block.lines[head].text.clone();
    let mut head_text = original_head.clone();

    let keyword = if let Some(info) = &head_info {
        if let Some(canonical) = config.canonical_keyword(&info.word, language) {
            let zone = original_head[info.zone_start..info.zone_end].to_string();

            if zone != canonical {
                let mut rebuilt = String::with_capacity(original_head.len());
                rebuilt.push_str(&original_head[..info.zone_start]);
                rebuilt.push_str(&canonical);
                rebuilt.push_str(&original_head[info.zone_end..]);
                head_text = rebuilt;
                actions.push(Action::Normalized);
            }

            Some(Keyword {
                raw: zone,
                canonical,
            })
        } else {
            actions.push(Action::NoKeyword);
            None
        }
    } else {
        actions.push(Action::NoKeyword);
        None
    };

    if block.lines[..effective]
        .iter()
        .any(|line| !line.text.is_ascii())
    {
        actions.push(Action::NonAscii);
    }

    let max = config.max_lines.max(1);

    if effective - head > max {
        let lines = effective - head;
        head_text = mark_truncated(&head_text, layout);
        actions.push(Action::Truncated { lines, max });
        let last_kept = head + max - 1;

        if let Some(close) = &block.close {
            let start = block.lines[last_kept].end();
            let end = close.start;

            if start <= end {
                edits.push(TextEdit {
                    span: Span::new(start, end),
                    replacement: close.prefix.clone(),
                });
            }
        } else if let Some(first_dropped) = block.lines.get(head + max) {
            let last_dropped = block.lines.last().unwrap_or(first_dropped);
            edits.push(TextEdit {
                span: Span::new(first_dropped.line_start, last_dropped.line_end),
                replacement: String::new(),
            });
        }
    }

    if head_text != original_head {
        let head_line = &block.lines[head];
        edits.push(TextEdit {
            span: Span::new(head_line.start, head_line.end()),
            replacement: head_text,
        });
    }

    Outcome {
        actions,
        keyword,
        edits,
    }
}

#[cfg(test)]
mod tests;
