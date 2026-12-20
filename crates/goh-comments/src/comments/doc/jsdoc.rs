use super::{Signal, strip_block_decoration};

const JSDOC_TAGS: &[&str] = &[
    "@param",
    "@returns",
    "@return",
    "@throws",
    "@type",
    "@typedef",
    "@property",
    "@example",
    "@deprecated",
    "@description",
    "@summary",
    "@remarks",
    "@template",
    "@see",
    "@extends",
    "@implements",
    "@default",
    "@enum",
    "@private",
    "@public",
];

const JSDOC_LINKS: &[&str] = &["link", "linkcode", "linkplain"];

fn has_block_tag(line: &str) -> bool {
    JSDOC_TAGS.iter().any(|tag| {
        line.strip_prefix(tag).is_some_and(|rest| {
            rest.is_empty()
                || !rest
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        })
    })
}

fn has_inline_link(line: &str) -> bool {
    line.match_indices("{@").any(|(start, _)| {
        let after = &line[start + 2..];
        let name_len = after.bytes().take_while(u8::is_ascii_alphanumeric).count();
        let name = &after[..name_len];
        let boundary = after[name_len..].chars().next();
        JSDOC_LINKS.contains(&name) && boundary.is_none_or(|ch| ch.is_whitespace() || ch == '}')
    })
}

fn has_type_brace(line: &str) -> bool {
    let mut rest = line;

    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            return false;
        };
        let inner = &after[..end];

        if inner.chars().any(|c| c.is_ascii_alphabetic()) {
            return true;
        }

        rest = &after[end + 1..];
    }

    false
}

// NOTE: the marker alone is not proof of documentation: a plain note is often
// wrapped into a `/** */`. A real doc carries a tag, type, link or code.
pub(crate) fn signal(contents: &[String]) -> Option<Signal> {
    for line in contents {
        let line = strip_block_decoration(line);
        let line = line.trim();

        if has_block_tag(line) {
            return Some(Signal::Tag);
        }

        if has_inline_link(line) {
            return Some(Signal::Link);
        }

        if line.contains("```") {
            return Some(Signal::Code);
        }

        if line.contains("http://") || line.contains("https://") || line.contains("](") {
            return Some(Signal::Link);
        }

        if has_type_brace(line) {
            return Some(Signal::Type);
        }
    }

    None
}

const DECLARATION_WORDS: &[&str] = &[
    "abstract",
    "async",
    "class",
    "const",
    "constructor",
    "declare",
    "enum",
    "export",
    "function",
    "import",
    "interface",
    "let",
    "module",
    "namespace",
    "type",
    "var",
];

const MEMBER_MODIFIERS: &[&str] = &[
    "abstract",
    "async",
    "declare",
    "export",
    "get",
    "override",
    "private",
    "protected",
    "public",
    "readonly",
    "set",
    "static",
];

fn starts_with_word(line: &str, word: &str) -> bool {
    let Some(rest) = line.strip_prefix(word) else {
        return false;
    };
    rest.starts_with(|ch: char| ch.is_whitespace() || ch == '(')
}

fn strip_modifier(line: &str) -> Option<&str> {
    MEMBER_MODIFIERS.iter().find_map(|modifier| {
        line.strip_prefix(modifier)
            .filter(|rest| rest.starts_with(char::is_whitespace))
    })
}

// NOTE: a member is `name?: Type`, the shape every prop description in a
// `ts` type literal has; without the colon it is a statement, not a member.
fn is_member_signature(line: &str) -> bool {
    let mut rest = line.trim_start();

    while let Some(stripped) = strip_modifier(rest) {
        rest = stripped.trim_start();
    }

    let bytes = rest.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };

    if !(first.is_ascii_alphabetic() || *first == b'_' || *first == b'$') {
        return false;
    }

    let mut index = 1;

    while index < bytes.len()
        && (bytes[index].is_ascii_alphanumeric() || matches!(bytes[index], b'_' | b'$'))
    {
        index += 1;
    }

    while bytes.get(index) == Some(&b' ') {
        index += 1;
    }

    if matches!(bytes.get(index), Some(b'?' | b'!')) {
        index += 1;

        while bytes.get(index) == Some(&b' ') {
            index += 1;
        }
    }

    bytes.get(index) == Some(&b':')
}

fn is_declaration_line(line: &str) -> bool {
    let line = line.trim_start();
    DECLARATION_WORDS
        .iter()
        .any(|word| starts_with_word(line, word))
        || is_member_signature(line)
}

// NOTE: the block must touch the declaration, no blank line: TypeScript
// attaches JSDoc only to the immediately following item, so a detached block
// documents nothing and stays a plain comment.
pub(super) fn is_attached_to_declaration(line: Option<&str>) -> bool {
    line.is_some_and(is_declaration_line)
}
