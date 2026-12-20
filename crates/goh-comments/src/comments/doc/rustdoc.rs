use super::{Signal, strip_block_decoration};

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

pub(super) fn is_public_rust_declaration(line: Option<&str>) -> bool {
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
