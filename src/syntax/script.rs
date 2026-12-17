use std::collections::BTreeMap;
use std::path::Path;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrayExpression, ArrowFunctionExpression, BindingPattern, CallExpression, Class, Decorator,
    Function, ImportDeclaration, JSXAttribute, NewExpression, StaticMemberExpression,
    TSEnumDeclaration, TSInterfaceDeclaration, TSTypeAliasDeclaration, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::config::TokensParserConfig;
use oxc_parser::{ParseOptions, Source};
use oxc_span::{GetSpan, SourceType};
use oxc_syntax::scope::ScopeFlags;

use super::{Construct, ConstructKind, SyntaxModel};

struct Collector<'a> {
    source: &'a str,
    constructs: Vec<Construct>,
    scope: Vec<String>,
    owners: Vec<String>,
    counts: BTreeMap<String, usize>,
    parent: Option<usize>,
}

impl<'a> Collector<'a> {
    fn text(&self, span: oxc_span::Span) -> String {
        normalize(&self.source[span.start as usize..span.end as usize])
    }

    fn scope_path(&self) -> String {
        self.scope.join("::")
    }

    fn next_key(&mut self, base: String) -> String {
        let count = self.counts.entry(base.clone()).or_default();
        *count += 1;
        format!("{base}#{count}")
    }

    fn current_owner(&self) -> String {
        self.owners.last().cloned().unwrap_or_default()
    }

    fn enter(&mut self, parent: Option<usize>) -> Option<usize> {
        std::mem::replace(&mut self.parent, parent)
    }

    fn leave(&mut self, previous: Option<usize>) {
        self.parent = previous;
    }

    fn push(
        &mut self,
        kind: ConstructKind,
        span: oxc_span::Span,
        key: Option<String>,
    ) -> Option<usize> {
        if span.start >= span.end {
            return None;
        }
        let index = self.constructs.len();
        self.constructs.push(Construct {
            kind,
            span: span.start as usize..span.end as usize,
            key,
            parent: self.parent,
        });
        Some(index)
    }

    fn add_unconditional(&mut self, kind: ConstructKind, start: u32, end: u32) {
        let span = oxc_span::Span::new(start, end);
        self.push(kind, span, None);
    }

    fn add_keyed(&mut self, kind: ConstructKind, start: u32, end: u32, key: String) {
        let span = oxc_span::Span::new(start, end);
        self.push(kind, span, Some(key));
    }

    fn arguments_span(&self, search_start: u32, end: u32) -> Option<(u32, u32)> {
        let bytes = self.source.as_bytes();
        let start = search_start as usize;
        let end = (end as usize).min(bytes.len());
        let open = (start..end).find(|index| bytes[*index] == b'(')?;
        Some((open as u32, end as u32))
    }

    fn add_function(
        &mut self,
        name: String,
        function_span: oxc_span::Span,
        signature_start: u32,
        signature_end: u32,
    ) -> Option<usize> {
        let key = self.next_key(format!("sig:{}:{}", self.scope_path(), name));
        let container = self.push(ConstructKind::Function, function_span, Some(key.clone()));
        let previous = self.enter(container);
        self.add_keyed(
            ConstructKind::Signature,
            signature_start,
            signature_end,
            key,
        );
        self.scope.push(format!("fn:{name}"));
        previous
    }
}

fn normalize(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn binding_name(pattern: &BindingPattern) -> String {
    match pattern {
        BindingPattern::BindingIdentifier(identifier) => identifier.name.to_string(),
        _ => "pattern".to_string(),
    }
}

impl<'a> Visit<'a> for Collector<'a> {
    fn visit_decorator(&mut self, it: &Decorator<'a>) {
        if self.parent.is_some() {
            self.add_unconditional(ConstructKind::Attribute, it.span.start, it.span.end);
        }
        walk::walk_decorator(self, it);
    }

    fn visit_jsx_attribute(&mut self, it: &JSXAttribute<'a>) {
        if self.parent.is_some() {
            self.add_unconditional(ConstructKind::Attribute, it.span.start, it.span.end);
        }
        walk::walk_jsx_attribute(self, it);
    }

    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        self.add_unconditional(ConstructKind::Import, it.span.start, it.span.end);
        walk::walk_import_declaration(self, it);
    }

    fn visit_ts_interface_declaration(&mut self, it: &TSInterfaceDeclaration<'a>) {
        self.add_unconditional(ConstructKind::Declaration, it.span.start, it.span.end);
        walk::walk_ts_interface_declaration(self, it);
    }

    fn visit_ts_type_alias_declaration(&mut self, it: &TSTypeAliasDeclaration<'a>) {
        self.add_unconditional(ConstructKind::Declaration, it.span.start, it.span.end);
        walk::walk_ts_type_alias_declaration(self, it);
    }

    fn visit_ts_enum_declaration(&mut self, it: &TSEnumDeclaration<'a>) {
        self.add_unconditional(ConstructKind::Declaration, it.span.start, it.span.end);
        walk::walk_ts_enum_declaration(self, it);
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        let name = it
            .id
            .as_ref()
            .map(|id| id.name.to_string())
            .unwrap_or_else(|| format!("class:{}", it.span.start));
        let key = self.next_key(format!("class:{}:{}", self.scope_path(), name));
        let container = self.push(ConstructKind::Class, it.span, Some(key));
        let previous = self.enter(container);
        walk::walk_class(self, it);
        self.leave(previous);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        match &it.id {
            BindingPattern::ObjectPattern(_) | BindingPattern::ArrayPattern(_) => {
                let span = it.id.span();
                let key = self.next_key(format!("destructuring:{}", self.scope_path()));
                self.add_keyed(ConstructKind::Destructuring, span.start, span.end, key);
                walk::walk_variable_declarator(self, it);
            }
            _ => {
                let owner = binding_name(&it.id);
                let key = self.next_key(format!("var:{}:{}", self.scope_path(), owner));
                let container = self.push(ConstructKind::Statement, it.span, Some(key));
                let previous = self.enter(container);
                self.owners.push(owner);
                walk::walk_variable_declarator(self, it);
                self.owners.pop();
                self.leave(previous);
            }
        }
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let name = it
            .id
            .as_ref()
            .map(|id| id.name.to_string())
            .or_else(|| {
                let owner = self.current_owner();
                (!owner.is_empty()).then_some(owner)
            })
            .unwrap_or_else(|| format!("{}{}", self.scope_path(), it.span.start));
        let signature_end = it
            .body
            .as_ref()
            .map(|body| body.span.start)
            .unwrap_or(it.span.end);
        let previous = self.add_function(name.clone(), it.span, it.span.start, signature_end);
        walk::walk_function(self, it, flags);
        self.scope.pop();
        self.leave(previous);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        let owner = self.current_owner();
        let name = if owner.is_empty() {
            format!("{}{}", self.scope_path(), it.span.start)
        } else {
            owner
        };
        let body_start = it.body.span().start;
        let previous = self.add_function(name.clone(), it.span, it.span.start, body_start);
        walk::walk_arrow_function_expression(self, it);
        self.scope.pop();
        self.leave(previous);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let search_start = it
            .type_arguments
            .as_ref()
            .map(|arguments| arguments.span.end)
            .unwrap_or_else(|| it.callee.span().end);
        if let Some((start, end)) = self.arguments_span(search_start, it.span.end) {
            let callee = self.text(it.callee.span());
            let key = self.next_key(format!("call:{}:{}", self.scope_path(), callee));
            self.add_keyed(ConstructKind::CallArguments, start, end, key);
            self.scope.push(format!("call:{callee}"));
            walk::walk_call_expression(self, it);
            self.scope.pop();
        } else {
            walk::walk_call_expression(self, it);
        }
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        let search_start = it
            .type_arguments
            .as_ref()
            .map(|arguments| arguments.span.end)
            .unwrap_or_else(|| it.callee.span().end);
        if let Some((start, end)) = self.arguments_span(search_start, it.span.end) {
            let callee = self.text(it.callee.span());
            let key = self.next_key(format!("new:{}:{}", self.scope_path(), callee));
            self.add_keyed(ConstructKind::CallArguments, start, end, key);
            self.scope.push(format!("new:{callee}"));
            walk::walk_new_expression(self, it);
            self.scope.pop();
        } else {
            walk::walk_new_expression(self, it);
        }
    }

    fn visit_array_expression(&mut self, it: &ArrayExpression<'a>) {
        let owner = self.current_owner();
        let key = self.next_key(format!("array:{}:{}", self.scope_path(), owner));
        self.add_keyed(
            ConstructKind::ArrayElements,
            it.span.start,
            it.span.end,
            key,
        );
        self.scope.push("array".to_string());
        walk::walk_array_expression(self, it);
        self.scope.pop();
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        let bytes = self.source.as_bytes();
        let object_end = it.object.span().end as usize;
        let property_start = it.property.span.start as usize;
        let start = bytes[object_end..property_start]
            .iter()
            .rposition(|byte| *byte == b'.')
            .map(|offset| object_end + offset)
            .unwrap_or(property_start);
        self.add_unconditional(
            ConstructKind::MemberAccess,
            start as u32,
            it.property.span.end,
        );
        walk::walk_static_member_expression(self, it);
    }
}

pub fn parse(source: &str, file: &str) -> Option<SyntaxModel> {
    let source_type = SourceType::from_path(Path::new(file)).ok()?;
    let allocator = Allocator::default();
    let parsed = Source::from_str(source, source_type, &allocator);
    let result = parsed.parse_with_config(
        ParseOptions {
            parse_regular_expression: true,
            ..ParseOptions::default()
        },
        TokensParserConfig,
    );
    if result.fatal_error || !result.diagnostics.is_empty() {
        return None;
    }
    let mut collector = Collector {
        source,
        constructs: Vec::new(),
        scope: Vec::new(),
        owners: Vec::new(),
        counts: BTreeMap::new(),
        parent: None,
    };
    collector.visit_program(&result.program);
    Some(SyntaxModel::new(collector.constructs))
}
