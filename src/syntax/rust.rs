use std::collections::BTreeMap;
use std::ops::Range;

use proc_macro2::Span;
use rustc_lexer::{TokenKind, tokenize};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::Visit;

use super::{Region, RegionKind, SyntaxModel, Token};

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

    fn offset(&self, source: &str, line: usize, column: usize) -> usize {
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
    let first = lines.offset(source, start.line, start.column);
    let last = lines.offset(source, end.line, end.column);
    first.min(last)..first.max(last)
}

struct Collector<'a> {
    source: &'a str,
    lines: LineIndex,
    regions: Vec<Region>,
    scope: Vec<String>,
    owners: Vec<String>,
    counts: BTreeMap<String, usize>,
}

impl<'a> Collector<'a> {
    fn range<T: Spanned>(&self, node: &T) -> Range<usize> {
        span_range(node.span(), self.source, &self.lines)
    }

    fn token_range(&self, span: Span) -> Range<usize> {
        span_range(span, self.source, &self.lines)
    }

    fn text(&self, range: &Range<usize>) -> String {
        normalize(&self.source[range.clone()])
    }

    fn scope_path(&self) -> String {
        self.scope.join("::")
    }

    fn next_key(&mut self, base: String) -> String {
        let count = self.counts.entry(base.clone()).or_default();
        *count += 1;
        format!("{base}#{count}")
    }

    fn push_scope(&mut self, label: String) {
        self.scope.push(label);
    }

    fn pop_scope(&mut self) {
        self.scope.pop();
    }

    fn current_owner(&self) -> String {
        self.owners
            .last()
            .cloned()
            .unwrap_or_else(|| "".to_string())
    }

    fn add_unconditional(&mut self, kind: RegionKind, span: Range<usize>) {
        if span.start < span.end {
            self.regions.push(Region {
                kind,
                span,
                key: None,
            });
        }
    }

    fn add_keyed(&mut self, kind: RegionKind, span: Range<usize>, key: String) {
        if span.start < span.end {
            self.regions.push(Region {
                kind,
                span,
                key: Some(key),
            });
        }
    }

    fn add_macro_body(&mut self, span: Range<usize>) {
        if span.start < span.end {
            self.regions.push(Region {
                kind: RegionKind::MacroBody,
                span,
                key: None,
            });
        }
    }

    fn visit_fn_like(
        &mut self,
        name: &str,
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
        let key = self.next_key(format!("sig:{}:{}", self.scope_path(), name));
        self.add_keyed(RegionKind::Signature, start..block_start, key);
    }
}

fn normalize(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn pattern_is_destructuring(pattern: &syn::Pat) -> bool {
    matches!(
        pattern,
        syn::Pat::Struct(_) | syn::Pat::Tuple(_) | syn::Pat::TupleStruct(_) | syn::Pat::Slice(_)
    )
}

impl<'ast> Visit<'ast> for Collector<'_> {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.add_macro_body(self.range(mac));
        if let Ok(expressions) =
            Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated.parse2(mac.tokens.clone())
        {
            for expression in &expressions {
                self.visit_expr(expression);
            }
        }
        syn::visit::visit_macro(self, mac);
    }

    fn visit_attribute(&mut self, attribute: &'ast syn::Attribute) {
        let range = self.range(attribute);
        self.add_unconditional(RegionKind::Attribute, range);
        syn::visit::visit_attribute(self, attribute);
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        let range = self.range(item);
        self.add_unconditional(RegionKind::Import, range);
        syn::visit::visit_item_use(self, item);
    }

    fn visit_item_extern_crate(&mut self, item: &'ast syn::ItemExternCrate) {
        let range = self.range(item);
        self.add_unconditional(RegionKind::Import, range);
        syn::visit::visit_item_extern_crate(self, item);
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if item.content.is_none() {
            let range = self.range(item);
            self.add_unconditional(RegionKind::Import, range);
        } else {
            self.push_scope(format!("mod:{}", item.ident));
            syn::visit::visit_item_mod(self, item);
            self.pop_scope();
        }
    }

    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        let range = self.range(item);
        self.add_unconditional(RegionKind::Declaration, range);
        syn::visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
        let range = self.range(item);
        self.add_unconditional(RegionKind::Declaration, range);
        syn::visit::visit_item_enum(self, item);
    }

    fn visit_item_union(&mut self, item: &'ast syn::ItemUnion) {
        let range = self.range(item);
        self.add_unconditional(RegionKind::Declaration, range);
        syn::visit::visit_item_union(self, item);
    }

    fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
        let range = self.range(item);
        self.add_unconditional(RegionKind::Declaration, range);
        syn::visit::visit_item_type(self, item);
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let label = format!("impl:{}", self.text(&self.range(&item.self_ty)));
        self.push_scope(label);
        syn::visit::visit_item_impl(self, item);
        self.pop_scope();
    }

    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        self.push_scope(format!("trait:{}", item.ident));
        syn::visit::visit_item_trait(self, item);
        self.pop_scope();
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        let name = item.sig.ident.to_string();
        let block_start = self.token_range(item.block.brace_token.span.open()).start;
        self.visit_fn_like(&name, &item.sig, Some(&item.vis), block_start);
        self.push_scope(format!("fn:{name}"));
        syn::visit::visit_item_fn(self, item);
        self.pop_scope();
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        let name = item.sig.ident.to_string();
        let block_start = self.token_range(item.block.brace_token.span.open()).start;
        self.visit_fn_like(&name, &item.sig, Some(&item.vis), block_start);
        self.push_scope(format!("fn:{name}"));
        syn::visit::visit_impl_item_fn(self, item);
        self.pop_scope();
    }

    fn visit_trait_item_fn(&mut self, item: &'ast syn::TraitItemFn) {
        let name = item.sig.ident.to_string();
        let end = item
            .default
            .as_ref()
            .map(|block| self.token_range(block.brace_token.span.open()).start)
            .unwrap_or_else(|| self.range(&item.sig).end);
        let start = self.range(&item.sig).start;
        let key = self.next_key(format!("sig:{}:{}", self.scope_path(), name));
        self.add_keyed(RegionKind::Signature, start..end, key);
        self.push_scope(format!("fn:{name}"));
        syn::visit::visit_trait_item_fn(self, item);
        self.pop_scope();
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if pattern_is_destructuring(&local.pat) {
            let range = self.range(&local.pat);
            let key = self.next_key(format!("destructuring:{}", self.scope_path()));
            self.add_keyed(RegionKind::Destructuring, range, key);
        }
        let owner = self.text(&self.range(&local.pat));
        self.owners.push(owner);
        syn::visit::visit_local(self, local);
        self.owners.pop();
    }

    fn visit_expr_call(&mut self, expr: &'ast syn::ExprCall) {
        let open = self.token_range(expr.paren_token.span.open()).start;
        let close = self.token_range(expr.paren_token.span.close()).end;
        let callee = self.text(&self.range(&expr.func));
        let key = self.next_key(format!("call:{}:{}", self.scope_path(), callee));
        self.add_keyed(RegionKind::CallArguments, open..close, key);
        self.push_scope("call".to_string());
        syn::visit::visit_expr_call(self, expr);
        self.pop_scope();
    }

    fn visit_expr_method_call(&mut self, expr: &'ast syn::ExprMethodCall) {
        let open = self.token_range(expr.paren_token.span.open()).start;
        let close = self.token_range(expr.paren_token.span.close()).end;
        let method = expr.method.to_string();
        let key = self.next_key(format!("method:{}:{}", self.scope_path(), method));
        self.add_keyed(RegionKind::CallArguments, open..close, key);
        self.push_scope(format!("method:{method}"));
        syn::visit::visit_expr_method_call(self, expr);
        self.pop_scope();
    }

    fn visit_expr_array(&mut self, expr: &'ast syn::ExprArray) {
        let open = self.token_range(expr.bracket_token.span.open()).start;
        let close = self.token_range(expr.bracket_token.span.close()).end;
        let owner = self.current_owner();
        let base = format!("array:{}:{}", self.scope_path(), owner);
        let key = self.next_key(base);
        self.add_keyed(RegionKind::ArrayElements, open..close, key);
        syn::visit::visit_expr_array(self, expr);
    }

    fn visit_expr_field(&mut self, expr: &'ast syn::ExprField) {
        let dot = self.token_range(expr.dot_token.span).start;
        let end = self.range(&expr.member).end;
        self.add_unconditional(RegionKind::MemberAccess, dot..end);
        syn::visit::visit_expr_field(self, expr);
    }

    fn visit_expr_assign(&mut self, expr: &'ast syn::ExprAssign) {
        let owner = format!("assign:{}", self.text(&self.range(&expr.left)));
        self.owners.push(owner);
        syn::visit::visit_expr_assign(self, expr);
        self.owners.pop();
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
        regions: Vec::new(),
        scope: Vec::new(),
        owners: Vec::new(),
        counts: BTreeMap::new(),
    };
    collector.visit_file(&file);
    let mut tokens = Vec::new();
    let mut offset = 0usize;
    for token in tokenize(source) {
        let end = offset + token.len;
        let text = &source[offset..end];
        match token.kind {
            TokenKind::Whitespace => {}
            TokenKind::LineComment | TokenKind::BlockComment { .. } => {
                tokens.push(Token {
                    span: offset..end,
                    text: text.to_string(),
                    comment: true,
                });
            }
            _ => tokens.push(Token {
                span: offset..end,
                text: text.to_string(),
                comment: false,
            }),
        }
        offset = end;
    }
    Some(SyntaxModel::new(source, collector.regions, tokens))
}
