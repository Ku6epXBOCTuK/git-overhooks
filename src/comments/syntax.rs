use crate::syntax::Language;

use super::doc::DocPolicy;
use super::lexer::StringStyle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BlockDelimiters {
    pub(crate) open: &'static str,
    pub(crate) close: &'static str,
}

impl BlockDelimiters {
    pub(crate) const C: Self = Self {
        open: "/*",
        close: "*/",
    };
    pub(crate) const HTML: Self = Self {
        open: "<!--",
        close: "-->",
    };
}

pub(crate) struct Syntax {
    pub(crate) language: Language,
    pub(crate) line: &'static [&'static str],
    pub(crate) blocks: &'static [BlockDelimiters],
    pub(crate) doc: DocPolicy,
    pub(crate) strings: StringStyle,
}

pub(super) const SLASH: &[&str] = &["//"];
pub(super) const HASH: &[&str] = &["#"];
pub(super) const DASH: &[&str] = &["--"];
pub(super) const NO_BLOCKS: &[BlockDelimiters] = &[];
pub(super) const C_BLOCKS: &[BlockDelimiters] = &[BlockDelimiters::C];
pub(super) const C_HTML_BLOCKS: &[BlockDelimiters] = &[BlockDelimiters::C, BlockDelimiters::HTML];

pub(crate) fn syntax_for(language: Language) -> Syntax {
    let (line, blocks, doc, strings): (
        &'static [&'static str],
        &'static [BlockDelimiters],
        DocPolicy,
        StringStyle,
    ) = match language {
        Language::Rust => (SLASH, C_BLOCKS, DocPolicy::rustdoc(), StringStyle::Raw),
        Language::JsTs => (SLASH, C_BLOCKS, DocPolicy::jsdoc(), StringStyle::Backtick),
        Language::ComponentScript => (
            SLASH,
            C_HTML_BLOCKS,
            DocPolicy::jsdoc(),
            StringStyle::Backtick,
        ),
        Language::Markup => (SLASH, C_HTML_BLOCKS, DocPolicy::none(), StringStyle::Plain),
        Language::Css | Language::CFamily => {
            (SLASH, C_BLOCKS, DocPolicy::none(), StringStyle::Plain)
        }
        Language::Go => (SLASH, C_BLOCKS, DocPolicy::none(), StringStyle::Backtick),
        Language::Php => (SLASH, C_BLOCKS, DocPolicy::none(), StringStyle::Heredoc),
        Language::Python | Language::Toml => {
            (HASH, NO_BLOCKS, DocPolicy::none(), StringStyle::Triple)
        }
        Language::Shell | Language::Ruby => {
            (HASH, NO_BLOCKS, DocPolicy::none(), StringStyle::Heredoc)
        }
        Language::Yaml => (HASH, NO_BLOCKS, DocPolicy::none(), StringStyle::YamlBlock),
        Language::HashPlain => (HASH, NO_BLOCKS, DocPolicy::none(), StringStyle::Plain),
        Language::Lua => (DASH, NO_BLOCKS, DocPolicy::none(), StringStyle::LuaLong),
        Language::DashPlain => (DASH, NO_BLOCKS, DocPolicy::none(), StringStyle::Plain),
    };

    Syntax {
        language,
        line,
        blocks,
        doc,
        strings,
    }
}

pub(crate) fn extension_groups() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut groups: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    for (language, extension) in Language::extensions() {
        let marker = syntax_for(language).line[0];
        match groups.iter_mut().find(|(existing, _)| *existing == marker) {
            Some((_, extensions)) => extensions.push(extension),
            None => groups.push((marker, vec![extension])),
        }
    }
    groups
}
