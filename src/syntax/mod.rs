mod diff;
mod language;
mod lines;
mod markup;
mod rust;
mod script;

use std::ops::Range;

pub(crate) use diff::SyntaxDiff;
pub(crate) use language::{Language, SyntaxFamily};
pub(crate) use lines::{CellKind, FileSyntax, SyntaxLine};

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
}

impl SyntaxModel {
    pub(crate) fn new(nodes: Vec<SyntaxNode>, tokens: Vec<SourceToken>) -> Self {
        Self { nodes, tokens }
    }

    pub(crate) fn nodes(&self) -> &[SyntaxNode] {
        &self.nodes
    }

    pub(crate) fn tokens(&self) -> &[SourceToken] {
        &self.tokens
    }
}
