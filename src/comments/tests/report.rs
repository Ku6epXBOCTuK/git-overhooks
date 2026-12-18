use super::*;

#[test]
fn normalized_message_keeps_the_original_spelling() {
    let message = describe(
        &finding(Action::Normalized, Some("TODO"), Some("todo")),
        "NOTE:, TODO: or FIXME:",
        Mode::Report,
    );
    assert!(message.contains("'todo'"), "{message}");
    assert!(message.contains("'TODO'"), "{message}");
}
