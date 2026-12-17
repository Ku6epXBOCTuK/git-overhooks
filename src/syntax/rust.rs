use std::collections::BTreeSet;
use std::ops::Range;

use proc_macro2::{Delimiter, Span, TokenStream, TokenTree};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::Visit;

use super::{NodeKind, SourceToken, SyntaxModel, SyntaxNode};

struct LineIndex {
    lines: Vec<(usize, usize)>,
}

impl LineIndex {
    fn new(source: &str) -> Self {
        let mut lines = Vec::new();
        let mut start = 0usize;
        let bytes = source.as_bytes();
        while start < bytes.len() {
            let end = bytes[start..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map(|offset| start + offset)
                .unwrap_or(bytes.len());
            lines.push((start, end));
            start = end + 1;
        }
        Self { lines }
    }

    fn line_column(&self, source: &str, line: usize, column: usize) -> usize {
        let Some(&(start, end)) = self.lines.get(line.saturating_sub(1)) else {
            return source.len();
        };
        let slice = &source[start..end];
        slice
            .char_indices()
            .nth(column)
            .map(|(offset, _)| start + offset)
            .unwrap_or(end)
    }
}

fn span_range(span: Span, source: &str, lines: &LineIndex) -> Range<usize> {
    let start = span.start();
    let end = span.end();
    let first = lines.line_column(source, start.line, start.column);
    let last = lines.line_column(source, end.line, end.column);
    first.min(last)..first.max(last)
}

struct Collector<'a> {
    source: &'a str,
    lines: LineIndex,
    nodes: Vec<SyntaxNode>,
    roles: Vec<Range<usize>>,
    callees: Vec<Range<usize>>,
    parent: Option<usize>,
}

impl<'a> Collector<'a> {
    fn range<T: Spanned>(&self, node: &T) -> Range<usize> {
        span_range(node.span(), self.source, &self.lines)
    }

    fn token_range(&self, span: Span) -> Range<usize> {
        span_range(span, self.source, &self.lines)
    }

    fn enter(&mut self, parent: Option<usize>) -> Option<usize> {
        std::mem::replace(&mut self.parent, parent)
    }

    fn leave(&mut self, previous: Option<usize>) {
        self.parent = previous;
    }

    fn push(&mut self, kind: NodeKind, span: Range<usize>) -> Option<usize> {
        self.push_anchored(kind, span, None)
    }

    fn push_anchored(
        &mut self,
        kind: NodeKind,
        span: Range<usize>,
        anchor: Option<Range<usize>>,
    ) -> Option<usize> {
        if span.start >= span.end {
            return None;
        }
        let index = self.nodes.len();
        self.nodes.push(SyntaxNode {
            kind,
            span,
            parent: self.parent,
            anchor,
        });
        Some(index)
    }

    fn add(&mut self, kind: NodeKind, span: Range<usize>) {
        self.push(kind, span);
    }

    fn add_anchored(&mut self, kind: NodeKind, span: Range<usize>, anchor: Range<usize>) {
        self.push_anchored(kind, span, Some(anchor));
    }

    fn add_role(&mut self, range: Range<usize>) {
        if range.start < range.end {
            self.roles.push(range);
        }
    }

    fn item_span(&self, attrs: &[syn::Attribute], range: Range<usize>) -> Range<usize> {
        let start = attrs
            .iter()
            .map(|attr| self.range(attr).start)
            .min()
            .map(|attr_start| attr_start.min(range.start))
            .unwrap_or(range.start);
        start..range.end
    }

    fn add_function_attributes(&mut self, attrs: &[syn::Attribute]) {
        for attr in attrs {
            let range = self.range(attr);
            self.add(NodeKind::Attribute, range);
        }
    }

    fn add_signature(
        &mut self,
        attrs: &[syn::Attribute],
        sig: &syn::Signature,
        vis: Option<&syn::Visibility>,
        block_start: usize,
    ) {
        let sig_start = self.range(sig).start;
        let start = vis
            .map(|vis| self.range(vis))
            .filter(|range| range.start < range.end && range.start < sig_start)
            .map(|range| range.start)
            .unwrap_or(sig_start);
        self.add(NodeKind::Signature, start..block_start);
        self.add_function_attributes(attrs);
    }

    fn begin_function(
        &mut self,
        attrs: &[syn::Attribute],
        item_range: Range<usize>,
    ) -> Option<usize> {
        let span = self.item_span(attrs, item_range);
        let container = self.push(NodeKind::Function, span);
        self.enter(container)
    }
}

fn pattern_is_destructuring(pattern: &syn::Pat) -> bool {
    matches!(
        pattern,
        syn::Pat::Struct(_) | syn::Pat::Tuple(_) | syn::Pat::TupleStruct(_) | syn::Pat::Slice(_)
    )
}

fn member_chain_start(collector: &Collector<'_>, expr: &syn::ExprField) -> usize {
    let mut start = collector.token_range(expr.dot_token.span).start;
    let mut base = &expr.base;
    while let syn::Expr::Field(inner) = &**base {
        start = collector.token_range(inner.dot_token.span).start;
        base = &inner.base;
    }
    start
}

impl<'ast> Visit<'ast> for Collector<'_> {
    fn visit_ident(&mut self, ident: &'ast proc_macro2::Ident) {
        let range = self.token_range(ident.span());
        self.add_role(range);
    }

    fn visit_attribute(&mut self, _attribute: &'ast syn::Attribute) {}

    fn visit_lifetime(&mut self, _lifetime: &'ast syn::Lifetime) {}

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.add(NodeKind::MacroBody, self.range(mac));
        if let Ok(expressions) =
            Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated.parse2(mac.tokens.clone())
        {
            for expression in &expressions {
                self.visit_expr(expression);
            }
        }
    }

    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        if field.colon_token.is_none() {
            return;
        }
        syn::visit::visit_field_value(self, field);
    }

    fn visit_field_pat(&mut self, field: &'ast syn::FieldPat) {
        if field.colon_token.is_none() {
            return;
        }
        syn::visit::visit_field_pat(self, field);
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        let range = self.item_span(&item.attrs, self.range(item));
        self.add(NodeKind::Import, range);
        syn::visit::visit_item_use(self, item);
    }

    fn visit_item_extern_crate(&mut self, item: &'ast syn::ItemExternCrate) {
        let range = self.item_span(&item.attrs, self.range(item));
        self.add(NodeKind::Import, range);
        syn::visit::visit_item_extern_crate(self, item);
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if item.content.is_none() {
            let range = self.item_span(&item.attrs, self.range(item));
            self.add(NodeKind::Import, range);
        }
        syn::visit::visit_item_mod(self, item);
    }

    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        let range = self.item_span(&item.attrs, self.range(item));
        let container = self.push(NodeKind::Declaration, range);
        let previous = self.enter(container);
        syn::visit::visit_item_struct(self, item);
        self.leave(previous);
    }

    fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
        let range = self.item_span(&item.attrs, self.range(item));
        let container = self.push(NodeKind::Declaration, range);
        let previous = self.enter(container);
        syn::visit::visit_item_enum(self, item);
        self.leave(previous);
    }

    fn visit_item_union(&mut self, item: &'ast syn::ItemUnion) {
        let range = self.item_span(&item.attrs, self.range(item));
        let container = self.push(NodeKind::Declaration, range);
        let previous = self.enter(container);
        syn::visit::visit_item_union(self, item);
        self.leave(previous);
    }

    fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
        let range = self.item_span(&item.attrs, self.range(item));
        let container = self.push(NodeKind::Declaration, range);
        let previous = self.enter(container);
        syn::visit::visit_item_type(self, item);
        self.leave(previous);
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        syn::visit::visit_item_impl(self, item);
    }

    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        syn::visit::visit_item_trait(self, item);
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        let block_start = self.token_range(item.block.brace_token.span.open()).start;
        let previous = self.begin_function(&item.attrs, self.range(item));
        self.add_signature(&item.attrs, &item.sig, Some(&item.vis), block_start);
        syn::visit::visit_item_fn(self, item);
        self.leave(previous);
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        let block_start = self.token_range(item.block.brace_token.span.open()).start;
        let previous = self.begin_function(&item.attrs, self.range(item));
        self.add_signature(&item.attrs, &item.sig, Some(&item.vis), block_start);
        syn::visit::visit_impl_item_fn(self, item);
        self.leave(previous);
    }

    fn visit_trait_item_fn(&mut self, item: &'ast syn::TraitItemFn) {
        let end = item
            .default
            .as_ref()
            .map(|block| self.token_range(block.brace_token.span.open()).start)
            .unwrap_or_else(|| self.range(&item.sig).end);
        let start = self.range(&item.sig).start;
        let previous = self.begin_function(&item.attrs, self.range(item));
        self.add_function_attributes(&item.attrs);
        self.add(NodeKind::Signature, start..end);
        syn::visit::visit_trait_item_fn(self, item);
        self.leave(previous);
    }

    fn visit_stmt(&mut self, stmt: &'ast syn::Stmt) {
        match stmt {
            syn::Stmt::Local(_) | syn::Stmt::Item(_) => {
                syn::visit::visit_stmt(self, stmt);
            }
            syn::Stmt::Expr(expr, _) => {
                let range = self.range(expr);
                let container = self.push(NodeKind::Statement, range);
                let previous = self.enter(container);
                syn::visit::visit_stmt(self, stmt);
                self.leave(previous);
            }
            syn::Stmt::Macro(mac) => {
                let range = self.range(mac);
                let container = self.push(NodeKind::Statement, range);
                let previous = self.enter(container);
                syn::visit::visit_stmt(self, stmt);
                self.leave(previous);
            }
        }
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        let range = self.item_span(&local.attrs, self.range(local));
        let anchor = if pattern_is_destructuring(&local.pat) {
            None
        } else {
            Some(self.range(&local.pat))
        };
        let container = self.push_anchored(NodeKind::Statement, range, anchor);
        let previous = self.enter(container);
        if pattern_is_destructuring(&local.pat) {
            let range = self.range(&local.pat);
            self.add(NodeKind::Destructuring, range);
        }
        syn::visit::visit_local(self, local);
        self.leave(previous);
    }

    fn visit_expr_call(&mut self, expr: &'ast syn::ExprCall) {
        let open = self.token_range(expr.paren_token.span.open()).start;
        let close = self.token_range(expr.paren_token.span.close()).end;
        let anchor = self.range(&expr.func);
        self.callees.push(anchor.clone());
        self.add_anchored(NodeKind::CallArguments, open..close, anchor);
        syn::visit::visit_expr_call(self, expr);
    }

    fn visit_expr_method_call(&mut self, expr: &'ast syn::ExprMethodCall) {
        let open = self.token_range(expr.paren_token.span.open()).start;
        let close = self.token_range(expr.paren_token.span.close()).end;
        let anchor = self.token_range(expr.method.span());
        self.callees.push(anchor.clone());
        self.add_anchored(NodeKind::CallArguments, open..close, anchor);
        syn::visit::visit_expr_method_call(self, expr);
    }

    fn visit_expr_array(&mut self, expr: &'ast syn::ExprArray) {
        let open = self.token_range(expr.bracket_token.span.open()).start;
        let close = self.token_range(expr.bracket_token.span.close()).end;
        self.add(NodeKind::ArrayElements, open..close);
        syn::visit::visit_expr_array(self, expr);
    }

    fn visit_expr_field(&mut self, expr: &'ast syn::ExprField) {
        let start = member_chain_start(self, expr);
        let end = self.range(&expr.member).end;
        self.add(NodeKind::MemberAccess, start..end);
        syn::visit::visit_expr_field(self, expr);
    }

    fn visit_expr_assign(&mut self, expr: &'ast syn::ExprAssign) {
        syn::visit::visit_expr_assign(self, expr);
    }
}

pub fn parse(source: &str) -> Option<SyntaxModel> {
    if source.starts_with('\u{feff}') || (source.starts_with("#!") && !source.starts_with("#![")) {
        return None;
    }
    let file = syn::parse_file(source).ok()?;
    let lines = LineIndex::new(source);
    let mut collector = Collector {
        source,
        lines,
        nodes: Vec::new(),
        roles: Vec::new(),
        callees: Vec::new(),
        parent: None,
    };
    collector.visit_file(&file);
    let roles: BTreeSet<(usize, usize)> = collector
        .roles
        .into_iter()
        .map(|range| (range.start, range.end))
        .collect();
    let callees: BTreeSet<(usize, usize)> = collector
        .callees
        .into_iter()
        .map(|range| (range.start, range.end))
        .collect();
    let stream = source.parse::<TokenStream>().ok()?;
    let mut tokens = Vec::new();
    collect_tokens(
        stream,
        source,
        &collector.lines,
        &roles,
        &callees,
        &mut tokens,
    );
    Some(SyntaxModel::new(collector.nodes, tokens))
}

fn collect_tokens(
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
                    .map(str::to_string)
                    .unwrap_or_else(|| ident.to_string());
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
                    .map(str::to_string)
                    .unwrap_or_else(|| punct.as_char().to_string());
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
                    .map(str::to_string)
                    .unwrap_or_else(|| literal.to_string());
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
