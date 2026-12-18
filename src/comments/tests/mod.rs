use super::*;
use crate::comments;
use doc::DocPolicy;

fn syntax() -> Syntax {
    Syntax {
        language: crate::syntax::Language::JsTs,
        line: &["//"],
        blocks: &[syntax::BlockDelimiters::C],
        doc: DocPolicy::jsdoc(),
        strings: lexer::StringStyle::default(),
    }
}

fn rust_syntax() -> Syntax {
    syntax::syntax_for(crate::syntax::Language::Rust)
}

fn selection(
    root: &Path,
    file: &str,
    origin: crate::git_util::SourceOrigin,
) -> file_set::Selection {
    file_set::Selection {
        files: vec![file.to_string()],
        origin,
        skipped: Vec::new(),
        ignores: check::goh_ignores(root, &crate::common::test_app("comments")),
    }
}

fn run_rust(source: &str, mode: Mode) -> (Option<String>, Vec<Finding>) {
    process_source(
        source,
        "a.rs",
        &rust_syntax(),
        &CommentConfig::default(),
        mode,
    )
}

fn run(source: &str) -> (Option<String>, Vec<Finding>) {
    process_source(
        source,
        "a.rs",
        &syntax(),
        &CommentConfig::default(),
        Mode::Report,
    )
}

fn run_with_remove(source: &str) -> (Option<String>, Vec<Finding>) {
    process_source(
        source,
        "a.rs",
        &syntax(),
        &CommentConfig::default(),
        Mode::RewriteRemove,
    )
}

fn finding(action: Action, keyword: Option<&str>, original: Option<&str>) -> Finding {
    Finding {
        file: "a.rs".to_string(),
        line: 1,
        action,
        keyword: keyword.map(str::to_string),
        original: original.map(str::to_string),
    }
}

mod docs;
mod git;
mod lexer_comments;
mod pipeline;
mod report;
mod write;
