use std::collections::BTreeMap;
use std::path::Path;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrayExpression, ArrowFunctionExpression, BindingPattern, CallExpression, Decorator, Function,
    ImportDeclaration, JSXAttribute, NewExpression, StaticMemberExpression, TSEnumDeclaration,
    TSInterfaceDeclaration, TSTypeAliasDeclaration, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::config::TokensParserConfig;
use oxc_parser::{ParseOptions, Source};
use oxc_span::{GetSpan, SourceType};
use oxc_syntax::scope::ScopeFlags;

use super::{Region, RegionKind, SyntaxModel, Token};

struct Collector<'a> {
    source: &'a str,
    regions: Vec<Region>,
    scope: Vec<String>,
    owners: Vec<String>,
    counts: BTreeMap<String, usize>,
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

    fn add_unconditional(&mut self, kind: RegionKind, start: u32, end: u32) {
        if start < end {
            self.regions.push(Region {
                kind,
                span: start as usize..end as usize,
                key: None,
            });
        }
    }

    fn add_keyed(&mut self, kind: RegionKind, start: u32, end: u32, key: String) {
        if start < end {
            self.regions.push(Region {
                kind,
                span: start as usize..end as usize,
                key: Some(key),
            });
        }
    }

    fn arguments_span(&self, search_start: u32, end: u32) -> Option<(u32, u32)> {
        let bytes = self.source.as_bytes();
        let start = search_start as usize;
        let end = (end as usize).min(bytes.len());
        let open = (start..end).find(|index| bytes[*index] == b'(')?;
        Some((open as u32, end as u32))
    }

    fn add_signature(&mut self, name: String, start: u32, end: u32) {
        if start >= end {
            return;
        }
        let key = self.next_key(format!("sig:{}:{}", self.scope_path(), name));
        self.add_keyed(RegionKind::Signature, start, end, key);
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
        self.add_unconditional(RegionKind::Attribute, it.span.start, it.span.end);
        walk::walk_decorator(self, it);
    }

    fn visit_jsx_attribute(&mut self, it: &JSXAttribute<'a>) {
        self.add_unconditional(RegionKind::Attribute, it.span.start, it.span.end);
        walk::walk_jsx_attribute(self, it);
    }

    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        self.add_unconditional(RegionKind::Import, it.span.start, it.span.end);
        walk::walk_import_declaration(self, it);
    }

    fn visit_ts_interface_declaration(&mut self, it: &TSInterfaceDeclaration<'a>) {
        self.add_unconditional(RegionKind::Declaration, it.span.start, it.span.end);
        walk::walk_ts_interface_declaration(self, it);
    }

    fn visit_ts_type_alias_declaration(&mut self, it: &TSTypeAliasDeclaration<'a>) {
        self.add_unconditional(RegionKind::Declaration, it.span.start, it.span.end);
        walk::walk_ts_type_alias_declaration(self, it);
    }

    fn visit_ts_enum_declaration(&mut self, it: &TSEnumDeclaration<'a>) {
        self.add_unconditional(RegionKind::Declaration, it.span.start, it.span.end);
        walk::walk_ts_enum_declaration(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        match &it.id {
            BindingPattern::ObjectPattern(_) | BindingPattern::ArrayPattern(_) => {
                let span = it.id.span();
                let key = self.next_key(format!("destructuring:{}", self.scope_path()));
                self.add_keyed(RegionKind::Destructuring, span.start, span.end, key);
                walk::walk_variable_declarator(self, it);
            }
            _ => {
                let owner = binding_name(&it.id);
                self.owners.push(owner);
                walk::walk_variable_declarator(self, it);
                self.owners.pop();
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
        if let Some(body) = &it.body {
            self.add_signature(name.clone(), it.span.start, body.span.start);
        } else {
            self.add_signature(name.clone(), it.span.start, it.span.end);
        }
        self.scope.push(format!("fn:{name}"));
        walk::walk_function(self, it, flags);
        self.scope.pop();
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        let owner = self.current_owner();
        let name = if owner.is_empty() {
            format!("{}{}", self.scope_path(), it.span.start)
        } else {
            owner
        };
        let body_start = it.body.span().start;
        self.add_signature(name.clone(), it.span.start, body_start);
        self.scope.push(format!("fn:{name}"));
        walk::walk_arrow_function_expression(self, it);
        self.scope.pop();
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
            self.add_keyed(RegionKind::CallArguments, start, end, key);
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
            self.add_keyed(RegionKind::CallArguments, start, end, key);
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
        self.add_keyed(RegionKind::ArrayElements, it.span.start, it.span.end, key);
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
        self.add_unconditional(RegionKind::MemberAccess, start as u32, it.property.span.end);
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
        regions: Vec::new(),
        scope: Vec::new(),
        owners: Vec::new(),
        counts: BTreeMap::new(),
    };
    collector.visit_program(&result.program);
    let comment_spans: Vec<(usize, usize)> = result
        .program
        .comments
        .iter()
        .map(|comment| (comment.span.start as usize, comment.span.end as usize))
        .collect();
    let mut tokens: Vec<Token> = result
        .tokens
        .iter()
        .filter_map(|token| {
            let start = token.start() as usize;
            let end = token.end() as usize;
            if comment_spans
                .iter()
                .any(|(comment_start, comment_end)| start < *comment_end && *comment_start < end)
            {
                return None;
            }
            let text = source.get(start..end)?;
            (!text.is_empty()).then(|| Token {
                span: start..end,
                text: text.to_string(),
                comment: false,
            })
        })
        .collect();
    for comment in &result.program.comments {
        tokens.push(Token {
            span: comment.span.start as usize..comment.span.end as usize,
            text: source
                .get(comment.span.start as usize..comment.span.end as usize)
                .unwrap_or_default()
                .to_string(),
            comment: true,
        });
    }
    tokens.sort_by_key(|token| token.span.start);
    Some(SyntaxModel::new(source, collector.regions, tokens))
}
