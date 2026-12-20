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

mod jsdoc;
mod rustdoc;

use jsdoc::{is_attached_to_declaration, signal};
use rustdoc::{is_public_rust_declaration, rust_signal};

fn strip_block_decoration(raw: &str) -> String {
    let trimmed = raw.trim_start();
    let without_star = trimmed.strip_prefix('*').unwrap_or(trimmed);
    without_star
        .strip_prefix(' ')
        .unwrap_or(without_star)
        .to_string()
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
