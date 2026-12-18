use super::*;

#[test]
fn comment_after_block_close_is_reported() {
    let source = "/* eslint-disable */ // plain note\n";
    let (_, findings) = run(source);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, 1);
    assert_eq!(findings[0].action, Action::NoKeyword);
}

#[test]
fn comment_on_block_close_line_is_reported() {
    let source = "/* eslint-disable\n*/ // plain note\n";
    let (_, findings) = run(source);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, 2);
}

#[test]
fn comment_after_triple_quote_close_is_reported() {
    let syntax = syntax::syntax_for(crate::syntax::Language::Python);
    let source = "x = \"\"\"\ntext\n\"\"\" # plain note\n";
    let (_, findings) = process_source(
        source,
        "a.py",
        &syntax,
        &CommentConfig::default(),
        Mode::Report,
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, 3);
}

#[test]
fn comment_after_yaml_block_scalar_dedent_is_reported() {
    let syntax = syntax::syntax_for(crate::syntax::Language::Yaml);
    let source = "key: |\n  text\nnext: 1 # plain note\n";
    let (_, findings) = process_source(
        source,
        "a.yaml",
        &syntax,
        &CommentConfig::default(),
        Mode::Report,
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, 3);
}
