use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarkupKind {
    Component,
    Document,
    Styles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SyntaxFamily {
    Rust,
    Script,
    Markup(MarkupKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Language {
    Rust,
    JsTs,
    ComponentScript,
    Markup,
    Css,
    CFamily,
    Go,
    Php,
    Python,
    Toml,
    Shell,
    Ruby,
    Yaml,
    HashPlain,
    Lua,
    DashPlain,
}

const EXTENSIONS: &[(Language, &[&str])] = &[
    (Language::Rust, &["rs"]),
    (
        Language::JsTs,
        &["js", "jsx", "ts", "tsx", "mts", "cts", "mjs", "cjs"],
    ),
    (Language::ComponentScript, &["svelte", "vue", "astro"]),
    (Language::Markup, &["html", "htm", "xml", "svg"]),
    (Language::Css, &["css", "scss", "sass", "less"]),
    (
        Language::CFamily,
        &[
            "c", "h", "cc", "cpp", "hpp", "java", "kt", "kts", "cs", "swift", "scala", "m", "mm",
            "dart", "zig", "groovy", "gradle",
        ],
    ),
    (Language::Go, &["go"]),
    (Language::Php, &["php"]),
    (Language::Python, &["py"]),
    (Language::Toml, &["toml"]),
    (Language::Shell, &["sh", "bash", "zsh"]),
    (Language::Ruby, &["rb"]),
    (Language::Yaml, &["yaml", "yml"]),
    (
        Language::HashPlain,
        &[
            "fish", "ps1", "pl", "pm", "r", "jl", "ex", "exs", "nim", "make", "mk", "tf", "hcl",
            "cfg", "ini",
        ],
    ),
    (Language::Lua, &["lua"]),
    (Language::DashPlain, &["sql", "hs", "adb"]),
];

impl Language {
    pub(crate) fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        EXTENSIONS
            .iter()
            .find(|(_, extensions)| extensions.contains(&extension.as_str()))
            .map(|(language, _)| *language)
    }

    pub(crate) fn syntax_family(self) -> Option<SyntaxFamily> {
        match self {
            Self::Rust => Some(SyntaxFamily::Rust),
            Self::JsTs => Some(SyntaxFamily::Script),
            Self::ComponentScript => Some(SyntaxFamily::Markup(MarkupKind::Component)),
            Self::Markup => Some(SyntaxFamily::Markup(MarkupKind::Document)),
            Self::Css => Some(SyntaxFamily::Markup(MarkupKind::Styles)),
            _ => None,
        }
    }

    pub(crate) fn extensions() -> impl Iterator<Item = (Self, &'static str)> {
        EXTENSIONS.iter().flat_map(|(language, extensions)| {
            extensions
                .iter()
                .map(move |extension| (*language, *extension))
        })
    }

    pub(crate) fn from_config_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "rust" => Some(Self::Rust),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn recognizes_every_supported_extension() {
        let mut seen = BTreeSet::new();
        for (expected, extension) in Language::extensions() {
            assert!(seen.insert(extension), "duplicate extension: {extension}");
            let path = format!("file.{}", extension.to_ascii_uppercase());
            assert_eq!(
                Language::from_path(Path::new(&path)),
                Some(expected),
                "{path}"
            );
        }
    }

    #[test]
    fn ignores_unknown_and_missing_extensions() {
        assert_eq!(Language::from_path(Path::new("README.md")), None);
        assert_eq!(Language::from_path(Path::new("file.bin")), None);
        assert_eq!(Language::from_path(Path::new("Makefile")), None);
    }
}
