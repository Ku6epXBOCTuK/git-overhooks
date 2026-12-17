#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlainDocs {
    Allowed,
    Forbidden,
}

impl PlainDocs {
    fn allows(self) -> bool {
        matches!(self, Self::Allowed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DocPolicy {
    None,
    JsDoc { plain_allowed: PlainDocs },
    RustDoc { plain_allowed: PlainDocs },
}

impl DocPolicy {
    pub(crate) fn none() -> Self {
        Self::None
    }

    pub(crate) fn jsdoc() -> Self {
        Self::JsDoc {
            plain_allowed: PlainDocs::Forbidden,
        }
    }

    pub(crate) fn rustdoc() -> Self {
        Self::RustDoc {
            plain_allowed: PlainDocs::Forbidden,
        }
    }

    pub(crate) fn with_plain(self, plain: PlainDocs) -> Self {
        match self {
            Self::JsDoc { .. } => Self::JsDoc {
                plain_allowed: plain,
            },
            Self::RustDoc { .. } => Self::RustDoc {
                plain_allowed: plain,
            },
            Self::None => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Marker {
    Plain,
    Bang,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Signal {
    Tag,
    Link,
    Code,
    Type,
}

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

fn strip_block_decoration(raw: &str) -> String {
    let trimmed = raw.trim_start();
    let without_star = trimmed.strip_prefix('*').unwrap_or(trimmed);
    without_star
        .strip_prefix(' ')
        .unwrap_or(without_star)
        .to_string()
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

fn rust_code_indent(raw: &str) -> usize {
    let mut chars = raw.chars().peekable();
    let mut indent: usize = 0;
    let mut star = false;
    while let Some(ch) = chars.peek().copied() {
        match ch {
            ' ' => indent += 1,
            '*' if !star => star = true,
            _ => break,
        }
        chars.next();
    }
    if star {
        indent.saturating_sub(1)
    } else {
        indent
    }
}

fn is_rust_param_line(line: &str) -> bool {
    let Some(rest) = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .or_else(|| line.strip_prefix("| "))
    else {
        return false;
    };
    rest.starts_with('`') && rest[1..].contains('`')
}

// NOTE: a bare `/// note` is a note, not documentation. rustdoc markers only
// become documentation when the body carries a section, code, a link or a
// parameter description, the same way a JSDoc block needs a signal.
pub(crate) fn rust_signal(contents: &[String]) -> Option<Signal> {
    for raw in contents {
        let cleaned = strip_block_decoration(raw);
        let line = cleaned.trim();

        if line.starts_with('#') && line.len() > 1 {
            return Some(Signal::Tag);
        }
        if line.starts_with("```") || line.starts_with("    ") || rust_code_indent(raw) >= 4 {
            return Some(Signal::Code);
        }
        if line.contains("](")
            || line.contains("][")
            || line.contains("`]")
            || line.starts_with("<http")
        {
            return Some(Signal::Link);
        }
        if is_rust_param_line(line) {
            return Some(Signal::Tag);
        }
        if line.contains('`') {
            return Some(Signal::Code);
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
fn is_attached_to_declaration(line: Option<&str>) -> bool {
    line.is_some_and(is_declaration_line)
}

const RUST_PREFIXES: &[&str] = &["async", "unsafe", "default", "extern"];
const RUST_ITEMS: &[&str] = &[
    "fn",
    "struct",
    "enum",
    "trait",
    "impl",
    "mod",
    "const",
    "static",
    "type",
    "union",
    "use",
    "macro_rules!",
];

fn is_rust_field_signature(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || *first == b'_') {
        return false;
    }
    let mut index = 1;
    while bytes
        .get(index)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_'))
    {
        index += 1;
    }
    while bytes.get(index) == Some(&b'?') {
        index += 1;
    }
    while bytes.get(index) == Some(&b' ') {
        index += 1;
    }
    bytes.get(index) == Some(&b':')
}

fn is_public_rust_declaration(line: Option<&str>) -> bool {
    let Some(line) = line else {
        return false;
    };
    let Some(after_pub) = line.trim_start().strip_prefix("pub") else {
        return false;
    };
    let rest = if let Some(after_paren) = after_pub.strip_prefix('(') {
        let Some(end) = after_paren.find(')') else {
            return false;
        };
        after_paren[end + 1..].trim_start()
    } else if after_pub.starts_with(char::is_whitespace) {
        after_pub.trim_start()
    } else {
        return false;
    };

    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let mut index = 0;
    while tokens
        .get(index)
        .is_some_and(|token| RUST_PREFIXES.contains(token))
    {
        index += 1;
        if tokens
            .get(index)
            .is_some_and(|token| token.starts_with('"'))
        {
            index += 1;
        }
    }
    is_rust_field_signature(rest)
        || tokens
            .get(index)
            .is_some_and(|token| RUST_ITEMS.contains(token))
}

// NOTE: a tag alone can disguise a note as JSDoc; a detached block documents
// nothing in TypeScript, so both the tagged and plain paths need attachment.
pub(crate) fn is_documentation(
    contents: &[String],
    next: Option<&str>,
    marker: Marker,
    policy: DocPolicy,
) -> bool {
    match policy {
        DocPolicy::None => false,
        DocPolicy::JsDoc { plain_allowed } => {
            is_attached_to_declaration(next)
                && (signal(contents).is_some()
                    || (marker == Marker::Plain && plain_allowed.allows()))
        }
        DocPolicy::RustDoc { plain_allowed } => {
            let attached = marker == Marker::Bang || is_public_rust_declaration(next);
            attached
                && (rust_signal(contents).is_some()
                    || (marker == Marker::Plain && plain_allowed.allows()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contents(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| (*line).to_string()).collect()
    }

    fn documented(
        lines: &[&str],
        next: Option<&str>,
        marker: Marker,
        plain_allowed: PlainDocs,
    ) -> bool {
        is_documentation(
            &contents(lines),
            next,
            marker,
            DocPolicy::jsdoc().with_plain(plain_allowed),
        )
    }

    #[test]
    fn tag_is_a_signal() {
        assert_eq!(
            signal(&contents(&["* @param {string} a - x"])),
            Some(Signal::Tag)
        );
        assert_eq!(
            signal(&contents(&["* @description Text."])),
            Some(Signal::Tag)
        );
    }

    #[test]
    fn link_is_a_signal() {
        assert_eq!(
            signal(&contents(&["* see {@link helper}"])),
            Some(Signal::Link)
        );
        assert_eq!(
            signal(&contents(&["* see {@linkcode helper}"])),
            Some(Signal::Link)
        );
        assert_eq!(
            signal(&contents(&["* see {@linkplain Foo}"])),
            Some(Signal::Link)
        );
        assert_eq!(
            signal(&contents(&["* [docs](https://example.com)"])),
            Some(Signal::Link)
        );
    }

    #[test]
    fn malformed_tag_and_link_are_not_signals() {
        assert_eq!(signal(&contents(&["* see {@linksomething Foo"])), None);
        assert_eq!(signal(&contents(&["* @parameter x"])), None);
    }

    #[test]
    fn code_fence_is_a_signal() {
        assert_eq!(signal(&contents(&["* ```js"])), Some(Signal::Code));
    }

    #[test]
    fn type_brace_is_a_signal() {
        assert_eq!(
            signal(&contents(&["* value {string} here"])),
            Some(Signal::Type)
        );
    }

    #[test]
    fn plain_prose_has_no_signal() {
        assert_eq!(signal(&contents(&["* Formats a date."])), None);
    }

    #[test]
    fn tagged_block_above_declaration_is_documentation() {
        assert!(documented(
            &["* @deprecated use b"],
            Some("let x = 1;"),
            Marker::Plain,
            PlainDocs::Forbidden
        ));
    }

    #[test]
    fn detached_tagged_block_is_not_documentation() {
        assert!(!documented(
            &["* @description Text."],
            Some(""),
            Marker::Plain,
            PlainDocs::Forbidden
        ));
    }

    #[test]
    fn tagged_block_above_statement_is_not_documentation() {
        assert!(!documented(
            &["* @returns Text."],
            Some("return value;"),
            Marker::Plain,
            PlainDocs::Forbidden
        ));
    }

    #[test]
    fn plain_prose_needs_opt_in_and_attachment() {
        assert!(documented(
            &["* Text on the button."],
            Some("label?: string;"),
            Marker::Plain,
            PlainDocs::Allowed
        ));
        assert!(!documented(
            &["* Text on the button."],
            Some("label?: string;"),
            Marker::Plain,
            PlainDocs::Forbidden
        ));
        assert!(!documented(
            &["* Text on the button."],
            Some(""),
            Marker::Plain,
            PlainDocs::Allowed
        ));
    }

    #[test]
    fn bang_marker_is_never_plain_documentation() {
        assert!(!documented(
            &["* terse"],
            Some("export const size = 16;"),
            Marker::Bang,
            PlainDocs::Allowed
        ));
    }

    #[test]
    fn declaration_words_attach() {
        for next in [
            "function Button() {}",
            "export const size = 16",
            "interface Props {",
        ] {
            assert!(
                documented(
                    &["* @returns void"],
                    Some(next),
                    Marker::Plain,
                    PlainDocs::Forbidden
                ),
                "{next}"
            );
        }
    }

    #[test]
    fn member_signature_attaches() {
        assert!(documented(
            &["* @param a"],
            Some("  label?: string;"),
            Marker::Plain,
            PlainDocs::Forbidden
        ));
    }

    #[test]
    fn none_policy_never_documents() {
        assert!(!is_documentation(
            &contents(&["* @param {string} a"]),
            Some("let x = 1;"),
            Marker::Plain,
            DocPolicy::none()
        ));
    }

    #[test]
    fn rust_signals_are_detected() {
        let cases: &[&[&str]] = &[
            &[" ```rust"],
            &["     let x = 1;"],
            &[" # Examples"],
            &[" #![allow(dead_code)]"],
            &[" [`Item`] and more"],
            &[" [text](https://example.com)"],
            &[" - `arg`: the value"],
            &[" * `arg` - the value"],
            &[" | `arg` | the value |"],
            &[" use `foo` here"],
        ];
        for lines in cases {
            assert!(rust_signal(&contents(lines)).is_some(), "{lines:?}");
        }
    }

    #[test]
    fn rust_indented_code_signal_survives_block_star() {
        assert!(rust_signal(&contents(&[" *     let x = 1;"])).is_some());
    }

    #[test]
    fn rust_plain_prose_has_no_signal() {
        assert_eq!(rust_signal(&contents(&[" note"])), None);
    }

    #[test]
    fn rust_doc_with_signal_is_documentation() {
        assert!(is_documentation(
            &contents(&[" # Examples"]),
            Some("pub fn f() {}"),
            Marker::Plain,
            DocPolicy::rustdoc()
        ));
        assert!(is_documentation(
            &contents(&[" ```rust"]),
            None,
            Marker::Bang,
            DocPolicy::rustdoc()
        ));
    }

    #[test]
    fn rust_public_declaration_detection() {
        for line in [
            "pub fn f() {}",
            "pub(crate) fn f() {}",
            "pub(super) struct S;",
            "pub(in crate::inner) mod m;",
            "pub async unsafe fn f() {}",
            "pub extern \"C\" fn f() {}",
            "pub const X: u32 = 1;",
            "pub use foo::Bar;",
            "    pub broken_encoding: Vec<String>,",
            "pub(crate) field: u32,",
        ] {
            assert!(is_public_rust_declaration(Some(line)), "{line}");
        }
        for line in [
            "fn f() {}",
            "let x = 1;",
            "",
            "#[inline]",
            "pub(crate)",
            "pubfn f() {}",
            "// pub fn f() {}",
        ] {
            assert!(!is_public_rust_declaration(Some(line)), "{line}");
        }
        assert!(!is_public_rust_declaration(None));
    }

    #[test]
    fn rust_doc_needs_public_declaration() {
        assert!(!is_documentation(
            &contents(&[" # Examples"]),
            Some("fn internal() {}"),
            Marker::Plain,
            DocPolicy::rustdoc()
        ));
        assert!(!is_documentation(
            &contents(&[" # Examples"]),
            Some(""),
            Marker::Plain,
            DocPolicy::rustdoc()
        ));
        assert!(!is_documentation(
            &contents(&[" # Examples"]),
            Some("    let x = 1;"),
            Marker::Plain,
            DocPolicy::rustdoc()
        ));
    }

    #[test]
    fn rust_doc_without_signal_is_not_documentation() {
        assert!(!is_documentation(
            &contents(&[" note"]),
            Some("fn internal() {}"),
            Marker::Plain,
            DocPolicy::rustdoc()
        ));
    }

    #[test]
    fn rust_plain_doc_needs_opt_in() {
        assert!(is_documentation(
            &contents(&[" note"]),
            Some("pub fn f() {}"),
            Marker::Plain,
            DocPolicy::rustdoc().with_plain(PlainDocs::Allowed)
        ));
        assert!(!is_documentation(
            &contents(&[" note"]),
            Some("fn internal() {}"),
            Marker::Plain,
            DocPolicy::rustdoc().with_plain(PlainDocs::Allowed)
        ));
        assert!(!is_documentation(
            &contents(&[" note"]),
            None,
            Marker::Bang,
            DocPolicy::rustdoc().with_plain(PlainDocs::Allowed)
        ));
    }
}
