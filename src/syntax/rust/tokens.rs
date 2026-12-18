use std::collections::BTreeSet;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

use crate::syntax::SourceToken;

use super::{LineIndex, span_range};

pub(super) fn collect_tokens(
    stream: TokenStream,
    source: &str,
    lines: &LineIndex,
    roles: &BTreeSet<(usize, usize)>,
    callees: &BTreeSet<(usize, usize)>,
    tokens: &mut Vec<SourceToken>,
) {
    for tree in stream {
        match tree {
            TokenTree::Group(group) => {
                let open_range = span_range(group.span_open(), source, lines);
                tokens.push(SourceToken {
                    text: open_delimiter(group.delimiter()).to_string(),
                    span: open_range,
                    renameable: false,
                    callee: false,
                });
                collect_tokens(group.stream(), source, lines, roles, callees, tokens);
                let close_range = span_range(group.span_close(), source, lines);
                tokens.push(SourceToken {
                    text: close_delimiter(group.delimiter()).to_string(),
                    span: close_range,
                    renameable: false,
                    callee: false,
                });
            }
            TokenTree::Ident(ident) => {
                let range = span_range(ident.span(), source, lines);
                let text = source
                    .get(range.clone())
                    .map_or_else(|| ident.to_string(), str::to_string);
                let callee = callees
                    .iter()
                    .any(|(start, end)| *start <= range.start && range.end <= *end);
                tokens.push(SourceToken {
                    renameable: roles.contains(&(range.start, range.end)),
                    callee,
                    span: range,
                    text,
                });
            }
            TokenTree::Punct(punct) => {
                let range = span_range(punct.span(), source, lines);
                let text = source
                    .get(range.clone())
                    .map_or_else(|| punct.as_char().to_string(), str::to_string);
                tokens.push(SourceToken {
                    text,
                    span: range,
                    renameable: false,
                    callee: false,
                });
            }
            TokenTree::Literal(literal) => {
                let range = span_range(literal.span(), source, lines);
                let text = source
                    .get(range.clone())
                    .map_or_else(|| literal.to_string(), str::to_string);
                tokens.push(SourceToken {
                    text,
                    span: range,
                    renameable: false,
                    callee: false,
                });
            }
        }
    }
}

fn open_delimiter(delimiter: Delimiter) -> char {
    match delimiter {
        Delimiter::Parenthesis => '(',
        Delimiter::Brace => '{',
        Delimiter::Bracket => '[',
        Delimiter::None => '\0',
    }
}

fn close_delimiter(delimiter: Delimiter) -> char {
    match delimiter {
        Delimiter::Parenthesis => ')',
        Delimiter::Brace => '}',
        Delimiter::Bracket => ']',
        Delimiter::None => '\0',
    }
}
