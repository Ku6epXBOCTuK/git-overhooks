use crate::syntax::Language;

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
mod tests {
    use super::*;
    use crate::comments::{
        config::Directives,
        doc::DocPolicy,
        lexer::StringStyle,
        parser::{self, BlockDelimiters, Syntax},
    };

    fn slash() -> Syntax {
        Syntax {
            language: Language::JsTs,
            line: &["//"],
            blocks: &[BlockDelimiters::C],
            doc: DocPolicy::none(),
            strings: StringStyle::default(),
        }
    }

    fn script() -> Syntax {
        Syntax {
            language: Language::JsTs,
            line: &["//"],
            blocks: &[BlockDelimiters::C],
            doc: DocPolicy::jsdoc(),
            strings: StringStyle::default(),
        }
    }

    fn blocks(source: &str) -> Vec<CommentBlock> {
        parser::parse(source, &slash())
    }

    fn apply_edits(source: &str, outcome: &Outcome) -> String {
        let mut out = source.to_string();
        let mut edits = outcome.edits.clone();
        edits.sort_by_key(|edit| std::cmp::Reverse(edit.span.start));
        for edit in edits {
            out.replace_range(edit.span.start..edit.span.end, &edit.replacement);
        }
        out
    }

    fn outcome(source: &str) -> (Outcome, String) {
        let outcome = apply(
            &blocks(source).remove(0),
            &CommentConfig::default(),
            Language::JsTs,
        );
        let rendered = apply_edits(source, &outcome);
        (outcome, rendered)
    }

    fn rust_outcome(source: &str) -> Outcome {
        let syntax = parser::syntax_for(crate::syntax::Language::Rust);
        let block = parser::parse_with_doc(
            source,
            &syntax,
            crate::comments::doc::PlainDocs::Forbidden,
            &Directives::default(),
        )
        .remove(0);
        assert_eq!(block.kind, CommentKind::RustDoc);
        apply(&block, &CommentConfig::default(), syntax.language)
    }

    #[test]
    fn removes_comment_without_keyword() {
        let (outcome, _) = outcome("// just a comment\nlet x = 1;\n");
        assert!(outcome.actions.contains(&Action::NoKeyword));
    }

    #[test]
    fn keeps_note() {
        let source = "// NOTE: keep\n";
        let (outcome, rendered) = outcome(source);
        assert_eq!(outcome.actions, Vec::new());
        assert_eq!(rendered, source);
    }

    #[test]
    fn normalizes_variants() {
        let cases = [
            ("// to-do: x\n", "// TODO: x\n"),
            ("// TO-DO: x\n", "// TODO: x\n"),
            ("// fix-me: x\n", "// FIXME: x\n"),
            ("// FixMe: x\n", "// FIXME: x\n"),
        ];
        for (source, expected) in cases {
            let (outcome, rendered) = outcome(source);
            assert!(outcome.actions.contains(&Action::Normalized), "{source}");
            assert_eq!(rendered, expected);
        }
    }

    #[test]
    fn truncates_to_three_lines_with_note() {
        let source = "// NOTE: one\n// two\n// three\n// four\n// five\n";
        let (outcome, rendered) = outcome(source);
        assert_eq!(
            outcome.actions,
            vec![Action::Truncated { lines: 5, max: 3 }]
        );
        assert_eq!(rendered, "// NOTE: [cut] one\n// two\n// three\n");
    }

    #[test]
    fn normalizes_keyword_inside_block_comment() {
        let source = "/** to-do: fix it */\nlet x = 1;\n";
        let blocks = parser::parse(source, &script());
        let outcome = apply(&blocks[0], &CommentConfig::default(), Language::JsTs);
        assert!(outcome.actions.contains(&Action::Normalized));
        assert_eq!(
            apply_edits(source, &outcome),
            "/** TODO: fix it */\nlet x = 1;\n"
        );
    }

    #[test]
    fn truncates_block_comment_without_losing_star() {
        let source = "/**\n * NOTE: one\n * two\n * three\n * four\n */\nlet x = 1;\n";
        let blocks = parser::parse(source, &script());
        let outcome = apply(&blocks[0], &CommentConfig::default(), Language::JsTs);
        assert!(
            outcome
                .actions
                .contains(&Action::Truncated { lines: 4, max: 3 })
        );
        assert_eq!(
            apply_edits(source, &outcome),
            "/**\n * NOTE: [cut] one\n * two\n * three */\nlet x = 1;\n"
        );
    }

    #[test]
    fn detects_non_ascii() {
        let (outcome, _) = outcome("// NOTE: привет\n");
        assert!(outcome.actions.contains(&Action::NonAscii));
        assert_eq!(outcome.actions.len(), 1);
    }

    #[test]
    fn reports_length_and_keyword_together() {
        let source = "// plain text\n// second\n// third\n// fourth\n";
        let (outcome, _) = outcome(source);
        assert!(outcome.actions.contains(&Action::NoKeyword));
        assert!(
            outcome
                .actions
                .contains(&Action::Truncated { lines: 4, max: 3 })
        );
    }

    #[test]
    fn reports_non_ascii_and_length_together() {
        let source = "// NOTE: привет\n// second\n// third\n// fourth\n";
        let (outcome, _) = outcome(source);
        assert!(outcome.actions.contains(&Action::NonAscii));
        assert!(
            outcome
                .actions
                .contains(&Action::Truncated { lines: 4, max: 3 })
        );
    }

    #[test]
    fn recognizes_decorated_keywords() {
        let cases = [
            ("// **NOTE**: x\n", "// NOTE: x\n"),
            ("// *NOTE*: x\n", "// NOTE: x\n"),
            ("// [NOTE]: x\n", "// NOTE: x\n"),
            ("// [TODO]: x\n", "// TODO: x\n"),
            ("// - TODO: x\n", "// TODO: x\n"),
            ("// 1. FIXME: x\n", "// FIXME: x\n"),
            ("// 2. to-do: x\n", "// TODO: x\n"),
        ];

        for (source, expected) in cases {
            let (outcome, rendered) = outcome(source);
            assert!(!outcome.actions.contains(&Action::NoKeyword), "{source}");
            assert!(outcome.actions.contains(&Action::Normalized), "{source}");
            assert_eq!(rendered, expected);
        }
    }

    #[test]
    fn keeps_block_star_when_dropping_decorations() {
        let source = "/** **NOTE**: x */\nlet x = 1;\n";
        let blocks = parser::parse(source, &script());
        let outcome = apply(&blocks[0], &CommentConfig::default(), Language::JsTs);
        assert!(outcome.actions.contains(&Action::Normalized));
        assert_eq!(
            apply_edits(source, &outcome),
            "/** NOTE: x */\nlet x = 1;\n"
        );
    }

    #[test]
    fn keyword_on_the_second_line_is_ignored() {
        let (outcome, _) = outcome("// plain text\n// NOTE: x\n");
        assert!(outcome.actions.contains(&Action::NoKeyword));
    }

    #[test]
    fn decoration_only_line_is_skipped() {
        let source = "// **\n// NOTE: x\n";
        let (outcome, rendered) = outcome(source);
        assert_eq!(outcome.actions, Vec::new());
        assert_eq!(rendered, source);
    }

    #[test]
    fn render_keeps_code_around_trailing_comment() {
        let source = "let x = 1; // NOTE: it\n";
        let (outcome, rendered) = outcome(source);
        assert_eq!(rendered, source);
        assert_eq!(outcome.edits, Vec::<TextEdit>::new());
    }

    #[test]
    fn rust_doc_reports_only_ascii() {
        let outcome = rust_outcome("/// # Примеры\n/// text\npub fn f() {}\n");
        assert_eq!(outcome.actions, vec![Action::DocNonAscii]);
    }

    #[test]
    fn rust_doc_ascii_has_no_actions() {
        let outcome = rust_outcome("/// # Examples\n/// text\npub fn f() {}\n");
        assert_eq!(outcome.actions, Vec::new());
        assert!(outcome.keyword.is_none());
    }

    #[test]
    fn rust_doc_ignores_keyword_and_length() {
        let source = "/// # Examples\n/// note: one\n/// two\n/// three\n/// four\npub fn f() {}\n";
        let outcome = rust_outcome(source);
        assert_eq!(outcome.actions, Vec::new());
    }
}
