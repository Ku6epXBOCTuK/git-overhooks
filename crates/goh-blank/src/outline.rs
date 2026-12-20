use crate::lines::ByteSpan;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemKind {
    Import,
    Module,
    Constant,
    Declaration,
    Simple,
    Compound,
    Item,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListContext {
    Module,
    Block,
    Impl,
    Trait,
    Class,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Container {
    pub open: usize,
    pub close: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Item {
    pub span: ByteSpan,
    pub kind: ItemKind,
}

#[derive(Debug)]
pub(crate) struct List {
    pub context: ListContext,
    pub items: Vec<Item>,
    pub container: Option<Container>,
}

pub(crate) fn find_container(source: &str, span: ByteSpan) -> Option<Container> {
    let bytes = source.as_bytes();
    let start = span.start.min(bytes.len());
    let end = span.end.min(bytes.len());
    let slice = &bytes[start..end];
    let open_offset = slice.iter().position(|byte| *byte == b'{')?;
    let close_offset = slice.iter().rposition(|byte| *byte == b'}')?;

    if open_offset >= close_offset {
        return None;
    }

    Some(Container {
        open: start + open_offset,
        close: start + close_offset,
    })
}
