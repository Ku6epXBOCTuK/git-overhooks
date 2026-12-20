mod diff;
mod lines;
mod markup;
mod rust;
mod script;

use std::ops::Range;

pub(crate) use diff::{HunkPairs, SyntaxDiff};
pub(crate) use goh_core::Language;
pub(crate) use lines::{CellKind, FileSyntax, SyntaxLine};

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

pub(crate) fn family(language: Language) -> Option<SyntaxFamily> {
    match language {
        Language::Rust => Some(SyntaxFamily::Rust),
        Language::JsTs => Some(SyntaxFamily::Script),
        Language::ComponentScript => Some(SyntaxFamily::Markup(MarkupKind::Component)),
        Language::Markup => Some(SyntaxFamily::Markup(MarkupKind::Document)),
        Language::Css => Some(SyntaxFamily::Markup(MarkupKind::Styles)),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub(crate) enum SourceAnalysis {
    Parsed {
        diff: SyntaxDiff,
    },
    Fallback {
        old: FileSyntax,
        new: FileSyntax,
    },
    Markup {
        old: markup::MarkupSyntax,
        new: markup::MarkupSyntax,
    },
}

impl SourceAnalysis {
    pub(crate) fn parse(old: &str, new: &str, file: &str, family: SyntaxFamily) -> Self {
        match family {
            SyntaxFamily::Rust => {
                if let (Some(old_model), Some(new_model)) = (rust::parse(old), rust::parse(new)) {
                    return Self::Parsed {
                        diff: SyntaxDiff::new(old, new, old_model, new_model),
                    };
                }

                Self::Fallback {
                    old: lines::rust::parse(old),
                    new: lines::rust::parse(new),
                }
            }
            SyntaxFamily::Script => {
                if let (Some(old_model), Some(new_model)) =
                    (script::parse(old, file), script::parse(new, file))
                {
                    return Self::Parsed {
                        diff: SyntaxDiff::new(old, new, old_model, new_model),
                    };
                }

                Self::Fallback {
                    old: lines::script::parse(old),
                    new: lines::script::parse(new),
                }
            }
            SyntaxFamily::Markup(kind) => Self::Markup {
                old: markup::parse(old, kind),
                new: markup::parse(new, kind),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeKind {
    Declaration,
    Import,
    Signature,
    Attribute,
    Destructuring,
    CallArguments,
    ArrayElements,
    MemberAccess,
    MacroBody,
    Function,
    Statement,
    Class,
}

impl NodeKind {
    pub(crate) fn is_container(self) -> bool {
        matches!(self, Self::Function | Self::Statement | Self::Class)
    }

    pub(crate) fn is_editable(self) -> bool {
        !matches!(self, Self::MacroBody) && !self.is_container()
    }

    pub(crate) fn is_unconditional(self) -> bool {
        matches!(self, Self::Declaration | Self::Import | Self::MemberAccess)
    }

    pub(crate) fn is_materialization_unit(self) -> bool {
        !matches!(self, Self::Function | Self::Class | Self::MacroBody)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SyntaxNode {
    pub(crate) kind: NodeKind,
    pub(crate) span: Range<usize>,
    pub(crate) parent: Option<usize>,
    pub(crate) anchor: Option<Range<usize>>,
}

impl SyntaxNode {
    pub(crate) fn contains(&self, span: &Range<usize>) -> bool {
        self.span.start <= span.start && span.end <= self.span.end
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourceToken {
    pub(crate) text: String,
    pub(crate) span: Range<usize>,
    pub(crate) renameable: bool,
    pub(crate) callee: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct SyntaxModel {
    nodes: Vec<SyntaxNode>,
    tokens: Vec<SourceToken>,
    significant: Vec<Range<usize>>,
}

impl SyntaxModel {
    pub(crate) fn new(
        nodes: Vec<SyntaxNode>,
        tokens: Vec<SourceToken>,
        significant: Vec<Range<usize>>,
    ) -> Self {
        Self {
            nodes,
            tokens,
            significant,
        }
    }

    pub(crate) fn nodes(&self) -> &[SyntaxNode] {
        &self.nodes
    }

    pub(crate) fn tokens(&self) -> &[SourceToken] {
        &self.tokens
    }

    pub(crate) fn significant(&self) -> &[Range<usize>] {
        &self.significant
    }
}

pub(crate) fn significant_ranges(
    tokens: &[SourceToken],
    comments: Vec<Range<usize>>,
) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = tokens
        .iter()
        .map(|token| token.span.clone())
        .chain(comments)
        .filter(|range| range.start < range.end)
        .collect();
    ranges.sort_by_key(|range| (range.start, range.end));
    ranges.dedup();
    ranges
}
