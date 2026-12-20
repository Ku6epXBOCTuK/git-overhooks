use syn::spanned::Spanned;
use syn::visit::Visit;

use crate::lines::{ByteSpan, LineIndex};
use crate::outline::{Container, Item, ItemKind, List, ListContext, find_container};

struct Collector<'a> {
    source: &'a str,
    lines: &'a LineIndex<'a>,
    lists: Vec<List>,
}

impl Collector<'_> {
    fn span<T: Spanned>(&self, node: &T) -> ByteSpan {
        self.lines.span_range(node.span())
    }

    fn statement(&self, stmt: &syn::Stmt) -> Item {
        Item {
            span: self.span(stmt),
            kind: statement_kind(stmt),
        }
    }

    fn module_items<'b>(&self, items: impl IntoIterator<Item = &'b syn::Item>) -> Vec<Item> {
        items
            .into_iter()
            .map(|item| Item {
                span: self.span(item),
                kind: module_item_kind(item),
            })
            .collect()
    }

    fn push_block(&mut self, block: &syn::Block) {
        let container = find_container(
            self.source,
            self.lines.span_range(block.brace_token.span.join()),
        );
        self.lists.push(List {
            context: ListContext::Block,
            items: block
                .stmts
                .iter()
                .map(|stmt| self.statement(stmt))
                .collect(),
            container,
        });
    }

    fn container(&self, brace: &syn::token::Brace) -> Option<Container> {
        find_container(self.source, self.lines.span_range(brace.span.join()))
    }
}

fn module_item_kind(item: &syn::Item) -> ItemKind {
    match item {
        syn::Item::Use(_) | syn::Item::ExternCrate(_) => ItemKind::Import,
        syn::Item::Mod(module) if module.content.is_none() => ItemKind::Module,
        syn::Item::Const(_) | syn::Item::Static(_) => ItemKind::Constant,
        _ => ItemKind::Item,
    }
}

fn statement_kind(stmt: &syn::Stmt) -> ItemKind {
    match stmt {
        syn::Stmt::Local(_) => ItemKind::Declaration,
        syn::Stmt::Item(_) => ItemKind::Item,
        syn::Stmt::Macro(_) => ItemKind::Simple,
        syn::Stmt::Expr(expr, _) => expr_kind(expr),
    }
}

fn expr_kind(expr: &syn::Expr) -> ItemKind {
    match expr {
        syn::Expr::If(_)
        | syn::Expr::Match(_)
        | syn::Expr::ForLoop(_)
        | syn::Expr::While(_)
        | syn::Expr::Loop(_)
        | syn::Expr::Unsafe(_)
        | syn::Expr::Async(_)
        | syn::Expr::Block(_)
        | syn::Expr::TryBlock(_)
        | syn::Expr::Const(_) => ItemKind::Compound,
        _ => ItemKind::Simple,
    }
}

impl<'ast> Visit<'ast> for Collector<'_> {
    fn visit_file(&mut self, file: &'ast syn::File) {
        self.lists.push(List {
            context: ListContext::Module,
            items: self.module_items(&file.items),
            container: None,
        });
        syn::visit::visit_file(self, file);
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        self.push_block(block);
        syn::visit::visit_block(self, block);
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        self.lists.push(List {
            context: ListContext::Impl,
            items: item
                .items
                .iter()
                .map(|member| Item {
                    span: self.span(member),
                    kind: ItemKind::Item,
                })
                .collect(),
            container: self.container(&item.brace_token),
        });
        syn::visit::visit_item_impl(self, item);
    }

    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        self.lists.push(List {
            context: ListContext::Trait,
            items: item
                .items
                .iter()
                .map(|member| Item {
                    span: self.span(member),
                    kind: ItemKind::Item,
                })
                .collect(),
            container: self.container(&item.brace_token),
        });
        syn::visit::visit_item_trait(self, item);
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if let Some((brace, items)) = &item.content {
            self.lists.push(List {
                context: ListContext::Module,
                items: self.module_items(items),
                container: self.container(brace),
            });
        }

        syn::visit::visit_item_mod(self, item);
    }
}

pub(crate) fn extract(source: &str, lines: &LineIndex<'_>) -> Result<Vec<List>, String> {
    let file = syn::parse_file(source).map_err(|error| error.to_string())?;
    let mut collector = Collector {
        source,
        lines,
        lists: Vec::new(),
    };
    collector.visit_file(&file);
    Ok(collector.lists)
}
