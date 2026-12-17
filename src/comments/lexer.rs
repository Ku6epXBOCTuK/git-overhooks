use super::parser::Syntax;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StringStyle {
    #[default]
    Plain,
    Raw,
    Triple,
    Backtick,
    Heredoc,
    YamlBlock,
    LuaLong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Line,
    Block,
}

#[derive(Debug, Clone)]
pub struct CommentToken {
    pub kind: TokenKind,
    pub span: Span,
    pub open: &'static str,
    pub close: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct SourceLine {
    pub start: usize,
    pub text_end: usize,
    pub end: usize,
}

impl SourceLine {
    pub fn text<'a>(&self, source: &'a str) -> &'a str {
        &source[self.start..self.text_end]
    }
}

pub fn source_lines(source: &str) -> Vec<SourceLine> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'\n' {
            let mut text_end = index;
            if text_end > start && bytes[text_end - 1] == b'\r' {
                text_end -= 1;
            }
            lines.push(SourceLine {
                start,
                text_end,
                end: index + 1,
            });
            start = index + 1;
        }
        index += 1;
    }

    if start < bytes.len() {
        lines.push(SourceLine {
            start,
            text_end: bytes.len(),
            end: bytes.len(),
        });
    }

    lines
}

pub fn line_index(lines: &[SourceLine], offset: usize) -> usize {
    let index = lines.partition_point(|line| line.end <= offset);
    index.min(lines.len().saturating_sub(1))
}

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
        let ch = rest[cursor..].chars().next().unwrap();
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

    let indent = text
        .bytes()
        .take_while(|byte| byte.is_ascii_whitespace())
        .count();
    Some(indent)
}

fn line_string_end(text: &str, index: usize, quote: char) -> Option<usize> {
    let mut cursor = index + 1;

    while cursor < text.len() {
        let ch = text[cursor..].chars().next().unwrap();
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

pub fn tokenize(source: &str, syntax: &Syntax) -> Vec<CommentToken> {
    let lines = source_lines(source);
    let mut tokens = Vec::new();
    let mut state = State::Code;

    for line in &lines {
        let text = line.text(source);

        match &state {
            State::Heredoc { tag } => {
                if text.trim() == tag {
                    state = State::Code;
                }
                continue;
            }
            State::YamlBlock { indent } => {
                let indent = *indent;
                let trimmed = text.trim_start();
                if trimmed.is_empty() {
                    continue;
                }
                let current = text.len() - trimmed.len();
                if current > indent {
                    continue;
                }
                state = State::Code;
            }
            _ => {}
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
                    if let Some((next_state, next_index)) =
                        string_start(text, index, syntax.strings)
                    {
                        state = next_state;
                        index = next_index;
                        continue;
                    }
                    if syntax.strings == StringStyle::Heredoc
                        && let Some((tag, _)) = heredoc_start(text, index)
                    {
                        state = State::Heredoc { tag };
                        break;
                    }
                    if let Some(block) = syntax
                        .blocks
                        .iter()
                        .find(|block| text[index..].starts_with(block.open))
                    {
                        state = State::BlockComment {
                            start: line.start + index,
                            open: block.open,
                            close: block.close,
                        };
                        index += block.open.len();
                        continue;
                    }
                    let ch = text[index..].chars().next().unwrap();
                    if ch == '"' || ch == '\'' {
                        match line_string_end(text, index, ch) {
                            Some(end) => {
                                index = end;
                                continue;
                            }
                            None => break,
                        }
                    }
                    if let Some(marker) = line_marker_at(text, index, syntax) {
                        tokens.push(CommentToken {
                            kind: TokenKind::Line,
                            span: Span::new(line.start + index, line.text_end),
                            open: marker,
                            close: None,
                        });
                        break;
                    }
                    index = advance(text, index);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::doc::DocPolicy;
    use crate::comments::parser::BlockDelimiters;

    fn syntax(style: StringStyle) -> Syntax {
        Syntax {
            language: crate::syntax::Language::JsTs,
            line: &["//"],
            blocks: &[BlockDelimiters::C],
            doc: DocPolicy::jsdoc(false),
            strings: style,
        }
    }

    fn hash_syntax(style: StringStyle) -> Syntax {
        Syntax {
            language: crate::syntax::Language::Yaml,
            line: &["#"],
            blocks: &[],
            doc: DocPolicy::none(),
            strings: style,
        }
    }

    fn line_spans(source: &str, syntax: &Syntax) -> Vec<Span> {
        tokenize(source, syntax)
            .into_iter()
            .map(|token| token.span)
            .collect()
    }

    #[test]
    fn code_lines_have_no_tokens() {
        let source = "let x = 1;\n// real comment\n";
        assert_eq!(tokenize(source, &syntax(StringStyle::default())).len(), 1);
        assert_eq!(
            line_spans(source, &syntax(StringStyle::default())),
            vec![Span::new(11, 26)]
        );
    }

    #[test]
    fn raw_string_marks_inner_comment() {
        let source = "let a = r#\"\n    // text\n\"#;\n// real\n";
        let tokens = tokenize(source, &syntax(StringStyle::Raw));
        assert_eq!(tokens.len(), 1);
        assert_eq!(&source[tokens[0].span.start..tokens[0].span.end], "// real");
    }

    #[test]
    fn raw_string_ends_after_the_closing_hashes() {
        let source = "let a = r#\"x\"#;\n// real comment\n";
        let tokens = tokenize(source, &syntax(StringStyle::Raw));
        assert_eq!(tokens.len(), 1);
        assert_eq!(
            &source[tokens[0].span.start..tokens[0].span.end],
            "// real comment"
        );
    }

    #[test]
    fn unterminated_raw_string_runs_to_the_end_of_file() {
        let source = "let a = r#\"\n// text\n// more\n";
        assert!(tokenize(source, &syntax(StringStyle::Raw)).is_empty());
    }

    #[test]
    fn triple_quoted_string_marks_inner_comment() {
        let source = "x = \"\"\"\n# not a comment\n\"\"\"\n";
        assert!(tokenize(source, &syntax(StringStyle::Triple)).is_empty());
    }

    #[test]
    fn backtick_template_marks_inner_comment() {
        let source = "const s = `\n// text\n`;\n";
        assert!(tokenize(source, &syntax(StringStyle::Backtick)).is_empty());
    }

    #[test]
    fn heredoc_marks_inner_comment() {
        let source = "cat <<EOF\n# text\nEOF\n# real\n";
        let tokens = tokenize(source, &hash_syntax(StringStyle::Heredoc));
        assert_eq!(tokens.len(), 1);
        assert_eq!(&source[tokens[0].span.start..tokens[0].span.end], "# real");
    }

    #[test]
    fn yaml_block_scalar_marks_inner_comment() {
        let source = "key: |\n  # text\nnext: 1\n";
        let tokens = tokenize(source, &hash_syntax(StringStyle::YamlBlock));
        assert!(tokens.is_empty());
    }

    #[test]
    fn single_line_string_does_not_skip_the_next_line() {
        let source = "let s = \"a // b\";\n// real comment\n";
        let tokens = tokenize(source, &syntax(StringStyle::default()));
        assert_eq!(tokens.len(), 1);
        assert_eq!(
            &source[tokens[0].span.start..tokens[0].span.end],
            "// real comment"
        );
    }

    #[test]
    fn apostrophe_in_code_does_not_swallow_the_file() {
        let source = "let s = &'a str;\n// real comment\n";
        let tokens = tokenize(source, &syntax(StringStyle::default()));
        assert_eq!(tokens.len(), 1);
    }

    #[test]
    fn comment_text_is_not_scanned_as_a_string() {
        let source = "// it's a comment\nlet x = 1;\n";
        let tokens = tokenize(source, &syntax(StringStyle::default()));
        assert_eq!(tokens.len(), 1);
    }

    #[test]
    fn comment_after_closing_triple_quote_is_found() {
        let source = "x = \"\"\"\ntext\n\"\"\" // NOTE: tail\n";
        let tokens = tokenize(source, &syntax(StringStyle::Triple));
        assert_eq!(tokens.len(), 1);
        assert_eq!(
            &source[tokens[0].span.start..tokens[0].span.end],
            "// NOTE: tail"
        );
    }

    #[test]
    fn comment_after_block_close_is_found() {
        let source = "/* open\nclose */ // NOTE: tail\n";
        let tokens = tokenize(source, &syntax(StringStyle::default()));
        assert_eq!(tokens.len(), 2);
        assert_eq!(
            &source[tokens[1].span.start..tokens[1].span.end],
            "// NOTE: tail"
        );
    }

    #[test]
    fn comment_after_yaml_dedent_is_found() {
        let source = "key: |\n  text\nnext: 1 # NOTE: tail\n";
        let tokens = tokenize(source, &hash_syntax(StringStyle::YamlBlock));
        assert_eq!(tokens.len(), 1);
        assert_eq!(
            &source[tokens[0].span.start..tokens[0].span.end],
            "# NOTE: tail"
        );
    }
}
