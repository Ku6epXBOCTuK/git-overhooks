use super::*;
use crate::comments;
use doc::DocPolicy;
use goh_core::file_set;

fn syntax() -> Syntax {
    Syntax {
        language: goh_core::Language::JsTs,
        line: &["//"],
        blocks: &[syntax::BlockDelimiters::C],
        doc: DocPolicy::jsdoc(),
        strings: lexer::StringStyle::default(),
    }
}

fn rust_syntax() -> Syntax {
    syntax::syntax_for(goh_core::Language::Rust)
}

fn selection(
    root: &Path,
    file: &str,
    origin: goh_core::git_util::SourceOrigin,
) -> file_set::Selection {
    let files = SelectedFiles::new(
        vec![file.to_string()],
        Vec::new(),
        goh_core::ignore::Ignores::for_root(root, &crate::test_app("comments")),
    );

    match origin {
        goh_core::git_util::SourceOrigin::Index => file_set::Selection::Index(files),
        goh_core::git_util::SourceOrigin::Worktree => file_set::Selection::Worktree(files),
        _ => panic!("unknown source origin"),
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
