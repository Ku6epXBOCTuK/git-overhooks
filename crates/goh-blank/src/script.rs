use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ClassBody, ClassElement, Declaration, FunctionBody, ModuleDeclaration, Program, Statement,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};

use crate::lines::{ByteSpan, LineIndex};
use crate::outline::{Container, Item, ItemKind, List, ListContext, find_container};

struct Collector<'a> {
    source: &'a str,
    lines: &'a LineIndex<'a>,
    lists: Vec<List>,
}

impl<'a> Collector<'a> {
    fn byte_span(&self, span: oxc_span::Span) -> ByteSpan {
        self.lines.oxc_span(span)
    }

    fn container(&self, span: ByteSpan) -> Option<Container> {
        find_container(self.source, span)
    }

    fn statements(
        &self,
        statements: &[Statement<'a>],
        context: ListContext,
        span: Option<ByteSpan>,
    ) -> List {
        List {
            context,
            items: statements
                .iter()
                .map(|statement| Item {
                    span: self.byte_span(statement.span()),
                    kind: statement_kind(statement),
                })
                .collect(),
            container: span.and_then(|value| self.container(value)),
        }
    }
}

impl<'a> Visit<'a> for Collector<'_> {
    fn visit_program(&mut self, program: &Program<'a>) {
        self.lists
            .push(self.statements(&program.body, ListContext::Module, None));
        walk::walk_program(self, program);
    }

    fn visit_block_statement(&mut self, block: &oxc_ast::ast::BlockStatement<'a>) {
        let span = self.byte_span(block.span);
        self.lists.push(List {
            context: ListContext::Block,
            items: block
                .body
                .iter()
                .map(|statement| Item {
                    span: self.byte_span(statement.span()),
                    kind: statement_kind(statement),
                })
                .collect(),
            container: self.container(span),
        });
        walk::walk_block_statement(self, block);
    }

    fn visit_static_block(&mut self, block: &oxc_ast::ast::StaticBlock<'a>) {
        let span = self.byte_span(block.span);
        self.lists.push(List {
            context: ListContext::Block,
            items: block
                .body
                .iter()
                .map(|statement| Item {
                    span: self.byte_span(statement.span()),
                    kind: statement_kind(statement),
                })
                .collect(),
            container: self.container(span),
        });
        walk::walk_static_block(self, block);
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        let span = self.byte_span(body.span);
        self.lists.push(List {
            context: ListContext::Block,
            items: body
                .statements
                .iter()
                .map(|statement| Item {
                    span: self.byte_span(statement.span()),
                    kind: statement_kind(statement),
                })
                .collect(),
            container: self.container(span),
        });
        walk::walk_function_body(self, body);
    }

    fn visit_class_body(&mut self, body: &ClassBody<'a>) {
        let span = self.byte_span(body.span);
        self.lists.push(List {
            context: ListContext::Class,
            items: body
                .body
                .iter()
                .map(|element| Item {
                    span: self.byte_span(element.span()),
                    kind: class_element_kind(element),
                })
                .collect(),
            container: self.container(span),
        });
        walk::walk_class_body(self, body);
    }
}

fn class_element_kind(element: &ClassElement<'_>) -> ItemKind {
    match element {
        ClassElement::PropertyDefinition(_) | ClassElement::AccessorProperty(_) => {
            ItemKind::Declaration
        }
        ClassElement::StaticBlock(_)
        | ClassElement::MethodDefinition(_)
        | ClassElement::TSIndexSignature(_) => ItemKind::Item,
    }
}

fn statement_kind(statement: &Statement<'_>) -> ItemKind {
    match statement {
        Statement::BlockStatement(_)
        | Statement::DoWhileStatement(_)
        | Statement::ForInStatement(_)
        | Statement::ForOfStatement(_)
        | Statement::ForStatement(_)
        | Statement::IfStatement(_)
        | Statement::LabeledStatement(_)
        | Statement::SwitchStatement(_)
        | Statement::TryStatement(_)
        | Statement::WhileStatement(_)
        | Statement::WithStatement(_) => ItemKind::Compound,
        Statement::BreakStatement(_)
        | Statement::ContinueStatement(_)
        | Statement::DebuggerStatement(_)
        | Statement::EmptyStatement(_)
        | Statement::ExpressionStatement(_)
        | Statement::ReturnStatement(_)
        | Statement::ThrowStatement(_) => ItemKind::Simple,
        other => {
            if let Some(declaration) = other.as_declaration() {
                declaration_kind(declaration)
            } else if let Some(module) = other.as_module_declaration() {
                module_kind(module)
            } else {
                ItemKind::Item
            }
        }
    }
}

fn declaration_kind(declaration: &Declaration<'_>) -> ItemKind {
    match declaration {
        Declaration::VariableDeclaration(_) => ItemKind::Declaration,
        Declaration::FunctionDeclaration(_)
        | Declaration::ClassDeclaration(_)
        | Declaration::TSTypeAliasDeclaration(_)
        | Declaration::TSInterfaceDeclaration(_)
        | Declaration::TSEnumDeclaration(_)
        | Declaration::TSExternalModuleDeclaration(_)
        | Declaration::TSNamespaceDeclaration(_)
        | Declaration::TSGlobalDeclaration(_) => ItemKind::Item,
        Declaration::TSImportEqualsDeclaration(_) => ItemKind::Import,
    }
}

fn module_kind(module: &ModuleDeclaration<'_>) -> ItemKind {
    match module {
        ModuleDeclaration::ImportDeclaration(_)
        | ModuleDeclaration::ExportAllDeclaration(_)
        | ModuleDeclaration::ExportFromDeclaration(_)
        | ModuleDeclaration::ExportNamedDeclaration(_)
        | ModuleDeclaration::TSExportAssignment(_)
        | ModuleDeclaration::TSNamespaceExportDeclaration(_) => ItemKind::Import,
        ModuleDeclaration::ExportDeclaration(declaration) => {
            declaration_kind(&declaration.declaration)
        }
        ModuleDeclaration::ExportDefaultDeclaration(declaration) => {
            match &declaration.declaration {
                oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(_)
                | oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(_)
                | oxc_ast::ast::ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => {
                    ItemKind::Item
                }
                _ => ItemKind::Simple,
            }
        }
    }
}

pub(crate) fn extract(source: &str, lines: &LineIndex<'_>) -> Result<Vec<List>, String> {
    let allocator = Allocator::default();
    let source_type = SourceType::from_path("input.tsx").map_err(|error| error.to_string())?;
    let parsed = Parser::new(&allocator, source, source_type).parse();

    if parsed.fatal_error || !parsed.diagnostics.is_empty() {
        return Err(parsed
            .diagnostics
            .first()
            .map_or_else(|| "parse failed".to_string(), ToString::to_string));
    }

    let mut collector = Collector {
        source,
        lines,
        lists: Vec::new(),
    };
    collector.visit_program(&parsed.program);
    Ok(collector.lists)
}
