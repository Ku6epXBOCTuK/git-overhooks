use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrayExpression, ArrowFunctionExpression, AssignmentTargetPropertyIdentifier,
    BindingIdentifier, BindingPattern, BindingProperty, CallExpression, Class, Decorator,
    ExportSpecifier, Function, IdentifierName, IdentifierReference, ImportDeclaration,
    ImportSpecifier, JSXAttribute, LabelIdentifier, NewExpression, ObjectProperty,
    StaticMemberExpression, TSEnumDeclaration, TSInterfaceDeclaration, TSTypeAliasDeclaration,
    VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::config::TokensParserConfig;
use oxc_parser::{Kind, ParseOptions, Source};
use oxc_span::{GetSpan, SourceType};
use oxc_syntax::scope::ScopeFlags;

use super::{NodeKind, SourceToken, SyntaxModel, SyntaxNode};

struct Collector<'a> {
    source: &'a str,
    nodes: Vec<SyntaxNode>,
    roles: Vec<Range<usize>>,
    callees: Vec<Range<usize>>,
    parent: Option<usize>,
}

impl Collector<'_> {
    fn enter(&mut self, parent: Option<usize>) -> Option<usize> {
        std::mem::replace(&mut self.parent, parent)
    }

    fn leave(&mut self, previous: Option<usize>) {
        self.parent = previous;
    }

    fn push(&mut self, kind: NodeKind, span: oxc_span::Span) -> Option<usize> {
        self.push_anchored(kind, span, None)
    }

    fn push_anchored(
        &mut self,
        kind: NodeKind,
        span: oxc_span::Span,
        anchor: Option<oxc_span::Span>,
    ) -> Option<usize> {
        if span.start >= span.end {
            return None;
        }

        let index = self.nodes.len();
        self.nodes.push(SyntaxNode {
            kind,
            span: span.start as usize..span.end as usize,
            parent: self.parent,
            anchor: anchor.map(|range| range.start as usize..range.end as usize),
        });
        Some(index)
    }

    fn add(&mut self, kind: NodeKind, start: u32, end: u32) {
        self.push(kind, oxc_span::Span::new(start, end));
    }

    fn add_anchored(&mut self, kind: NodeKind, start: u32, end: u32, anchor: oxc_span::Span) {
        self.push_anchored(kind, oxc_span::Span::new(start, end), Some(anchor));
    }

    fn add_role(&mut self, span: oxc_span::Span) {
        if span.start < span.end {
            self.roles.push(span.start as usize..span.end as usize);
        }
    }

    fn arguments_span(&self, search_start: u32, end: u32) -> Option<(u32, u32)> {
        let bytes = self.source.as_bytes();
        let start = search_start as usize;
        let end = (end as usize).min(bytes.len());
        let open = (start..end).find(|index| bytes[*index] == b'(')?;
        Some((u32::try_from(open).ok()?, u32::try_from(end).ok()?))
    }

    fn add_function(
        &mut self,
        function_span: oxc_span::Span,
        signature_start: u32,
        signature_end: u32,
    ) -> Option<usize> {
        let container = self.push(NodeKind::Function, function_span);
        let previous = self.enter(container);
        self.add(NodeKind::Signature, signature_start, signature_end);
        previous
    }
}

impl<'a> Visit<'a> for Collector<'a> {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.add_role(it.span);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.add_role(it.span);
    }

    fn visit_identifier_name(&mut self, _it: &IdentifierName<'a>) {}

    fn visit_label_identifier(&mut self, _it: &LabelIdentifier<'a>) {}

    fn visit_import_specifier(&mut self, _it: &ImportSpecifier<'a>) {}

    fn visit_export_specifier(&mut self, _it: &ExportSpecifier<'a>) {}

    fn visit_object_property(&mut self, it: &ObjectProperty<'a>) {
        if it.shorthand {
            return;
        }

        walk::walk_object_property(self, it);
    }

    fn visit_binding_property(&mut self, it: &BindingProperty<'a>) {
        if it.shorthand {
            return;
        }

        walk::walk_binding_property(self, it);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        _it: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
    }

    fn visit_decorator(&mut self, it: &Decorator<'a>) {
        if self.parent.is_some() {
            self.add(NodeKind::Attribute, it.span.start, it.span.end);
        }

        walk::walk_decorator(self, it);
    }

    fn visit_jsx_attribute(&mut self, it: &JSXAttribute<'a>) {
        if self.parent.is_some() {
            self.add(NodeKind::Attribute, it.span.start, it.span.end);
        }

        walk::walk_jsx_attribute(self, it);
    }

    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        self.add(NodeKind::Import, it.span.start, it.span.end);
        walk::walk_import_declaration(self, it);
    }

    fn visit_ts_interface_declaration(&mut self, it: &TSInterfaceDeclaration<'a>) {
        self.add(NodeKind::Declaration, it.span.start, it.span.end);
        walk::walk_ts_interface_declaration(self, it);
    }

    fn visit_ts_type_alias_declaration(&mut self, it: &TSTypeAliasDeclaration<'a>) {
        self.add(NodeKind::Declaration, it.span.start, it.span.end);
        walk::walk_ts_type_alias_declaration(self, it);
    }

    fn visit_ts_enum_declaration(&mut self, it: &TSEnumDeclaration<'a>) {
        self.add(NodeKind::Declaration, it.span.start, it.span.end);
        walk::walk_ts_enum_declaration(self, it);
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        let container = self.push(NodeKind::Class, it.span);
        let previous = self.enter(container);
        walk::walk_class(self, it);
        self.leave(previous);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        match &it.id {
            BindingPattern::ObjectPattern(_) | BindingPattern::ArrayPattern(_) => {
                let span = it.id.span();
                self.add(NodeKind::Destructuring, span.start, span.end);
                walk::walk_variable_declarator(self, it);
            }
            _ => {
                let anchor = Some(it.id.span());
                let container = self.push_anchored(NodeKind::Statement, it.span, anchor);
                let previous = self.enter(container);
                walk::walk_variable_declarator(self, it);
                self.leave(previous);
            }
        }
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let signature_end = it.body.as_ref().map_or(it.span.end, |body| body.span.start);
        let previous = self.add_function(it.span, it.span.start, signature_end);
        walk::walk_function(self, it, flags);
        self.leave(previous);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        let body_start = it.body.span().start;
        let previous = self.add_function(it.span, it.span.start, body_start);
        walk::walk_arrow_function_expression(self, it);
        self.leave(previous);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let search_start = it
            .type_arguments
            .as_ref()
            .map_or_else(|| it.callee.span().end, |arguments| arguments.span.end);
        let callee = it.callee.span();
        self.callees
            .push(callee.start as usize..callee.end as usize);

        if let Some((start, end)) = self.arguments_span(search_start, it.span.end) {
            self.add_anchored(NodeKind::CallArguments, start, end, callee);
        }

        walk::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        let search_start = it
            .type_arguments
            .as_ref()
            .map_or_else(|| it.callee.span().end, |arguments| arguments.span.end);
        let callee = it.callee.span();
        self.callees
            .push(callee.start as usize..callee.end as usize);

        if let Some((start, end)) = self.arguments_span(search_start, it.span.end) {
            self.add_anchored(NodeKind::CallArguments, start, end, callee);
        }

        walk::walk_new_expression(self, it);
    }

    fn visit_array_expression(&mut self, it: &ArrayExpression<'a>) {
        self.add(NodeKind::ArrayElements, it.span.start, it.span.end);
        walk::walk_array_expression(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        let bytes = self.source.as_bytes();
        let object_end = it.object.span().end as usize;
        let property_start = it.property.span.start as usize;
        let start = bytes[object_end..property_start]
            .iter()
            .rposition(|byte| *byte == b'.')
            .map_or(property_start, |offset| object_end + offset);
        let Ok(start) = u32::try_from(start) else {
            return;
        };
        self.add(NodeKind::MemberAccess, start, it.property.span.end);
        self.add_role(it.property.span);
        walk::walk_static_member_expression(self, it);
    }
}

pub(super) fn parse(source: &str, file: &str) -> Option<SyntaxModel> {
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
        nodes: Vec::new(),
        roles: Vec::new(),
        callees: Vec::new(),
        parent: None,
    };
    collector.visit_program(&result.program);
    let roles: BTreeSet<(usize, usize)> = collector
        .roles
        .into_iter()
        .map(|range| (range.start, range.end))
        .collect();
    let mut tokens = Vec::new();

    for token in &result.tokens {
        let kind = token.kind();

        if kind.is_eof() || matches!(kind, Kind::Skip | Kind::HashbangComment) {
            continue;
        }

        let range = token.start() as usize..token.end() as usize;
        let text = source.get(range.clone()).map_or_default(str::to_string);
        let callee = collector
            .callees
            .iter()
            .any(|callee| callee.start <= range.start && range.end <= callee.end);
        tokens.push(SourceToken {
            renameable: roles.contains(&(range.start, range.end)),
            callee,
            span: range,
            text,
        });
    }

    let significant =
        super::significant_ranges(&tokens, super::lines::script::comment_ranges(source));
    Some(SyntaxModel::new(collector.nodes, tokens, significant))
}
