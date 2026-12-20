use super::TaskRef;

const DIRECTIVE_WORDS: [&str; 6] = ["closes", "close", "fixes", "fix", "resolves", "resolve"];

fn keyword_at(message: &str, index: usize) -> Option<usize> {
    let bytes = message.as_bytes();
    let starts_word = index == 0
        || !matches!(bytes[index - 1], b if b.is_ascii_alphanumeric() || b == b'_' || b == b'-');

    if !starts_word {
        return None;
    }

    for word in DIRECTIVE_WORDS {
        let end = index + word.len();

        if end > bytes.len() || !bytes[index..end].eq_ignore_ascii_case(word.as_bytes()) {
            continue;
        }

        let after_word = bytes.get(end);

        if after_word
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
        {
            continue;
        }

        if after_word.is_some_and(|byte| *byte == b':' || byte.is_ascii_whitespace()) {
            return Some(end);
        }
    }

    None
}

fn number_ref_at(message: &str, start: usize) -> Option<(TaskRef, usize)> {
    let bytes = message.as_bytes();
    let mut end = start + 1;

    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }

    if end == start + 1 {
        return None;
    }

    let boundary = bytes.get(end).is_none_or(|byte| {
        !byte.is_ascii_alphanumeric() && *byte != b'_' && *byte != b'-' && *byte != b'#'
    });

    if !boundary {
        return None;
    }

    let number = message
        .get(start + 1..end)?
        .parse::<u64>()
        .ok()
        .filter(|number| *number > 0)?;
    Some((TaskRef::Number(number), end))
}

fn parse_task_id_at(message: &str, start: usize) -> Option<(TaskRef, usize)> {
    let bytes = message.as_bytes();

    if bytes.get(start) == Some(&b'#') {
        return number_ref_at(message, start);
    }

    if !bytes.get(start).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }

    let mut end = start;

    while let Some(byte) = bytes.get(end)
        && (byte.is_ascii_alphanumeric() || *byte == b'-')
    {
        end += 1;
    }

    if bytes.get(end) == Some(&b'#') {
        return None;
    }

    let token = message.get(start..end)?;
    let (prefix, number) = token.rsplit_once('-')?;
    let number = number.parse::<i64>().ok().filter(|number| *number > 0)?;
    let prefix = prefix.to_ascii_uppercase();

    let valid_prefix = match prefix.split_once("-ARCH") {
        Some((base, suffix)) => {
            valid_base(base)
                && !suffix.is_empty()
                && !suffix.starts_with('0')
                && suffix.bytes().all(|byte| byte.is_ascii_digit())
        }
        None => valid_base(&prefix),
    };

    if !valid_prefix {
        return None;
    }

    Some((TaskRef::Key(format!("{prefix}-{number}")), end))
}

fn valid_base(base: &str) -> bool {
    (1..=6).contains(&base.len()) && base.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn skip_spaces_or_tabs(message: &str, mut index: usize) -> usize {
    let bytes = message.as_bytes();

    while bytes
        .get(index)
        .is_some_and(|byte| *byte == b' ' || *byte == b'\t')
    {
        index += 1;
    }

    index
}

fn starts_with_and(bytes: &[u8], index: usize) -> bool {
    let Some(word) = bytes.get(index..index + 3) else {
        return false;
    };
    word.eq_ignore_ascii_case(b"and")
        && !bytes
            .get(index + 3)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
}

fn parse_task_list(message: &str, mut index: usize, tasks: &mut Vec<TaskRef>) -> Option<usize> {
    let bytes = message.as_bytes();
    let mut parsed = false;

    while let Some((task, end)) = parse_task_id_at(message, index) {
        parsed = true;

        if !tasks.contains(&task) {
            tasks.push(task);
        }

        index = skip_spaces_or_tabs(message, end);

        if bytes.get(index) == Some(&b',') {
            index = skip_spaces_or_tabs(message, index + 1);
        } else if starts_with_and(bytes, index) {
            index = skip_spaces_or_tabs(message, index + 3);
        }
    }

    parsed.then_some(index)
}

pub(super) fn parse_task_refs(message: &str) -> Vec<TaskRef> {
    let mut tasks = Vec::new();
    let bytes = message.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        let Some(after_keyword) = keyword_at(message, index) else {
            index += 1;
            continue;
        };

        let mut next = after_keyword;

        if bytes.get(next) == Some(&b':') {
            next += 1;
        }

        next = skip_spaces_or_tabs(message, next);

        if let Some(consumed) = parse_task_list(message, next, &mut tasks) {
            index = consumed.max(after_keyword);
        } else {
            index = after_keyword;
        }
    }

    tasks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(value: &str) -> TaskRef {
        TaskRef::Key(value.to_string())
    }

    fn number(value: u64) -> TaskRef {
        TaskRef::Number(value)
    }

    #[test]
    fn parses_closing_directives_with_full_ids() {
        assert_eq!(
            parse_task_refs("feat: bug (closes GOH-3)"),
            vec![key("GOH-3")]
        );
        assert_eq!(
            parse_task_refs("Fixes goh-3, LOG-152 and GOH-4."),
            vec![key("GOH-3"), key("LOG-152"), key("GOH-4")]
        );
        assert_eq!(
            parse_task_refs("Closes: GOH-3\nResolves GOH-3 and GOH-ARCH1-2"),
            vec![key("GOH-3"), key("GOH-ARCH1-2")]
        );
        assert_eq!(
            parse_task_refs("Closes GOH-3 then fixes nothing, Resolves GOH-4"),
            vec![key("GOH-3"), key("GOH-4")]
        );
    }

    #[test]
    fn parses_closing_directives_with_hash_numbers() {
        assert_eq!(
            parse_task_refs("feat: bug (closes #3, #4)"),
            vec![number(3), number(4)]
        );
        assert_eq!(
            parse_task_refs("Closes #3 and #4, Fixes GOH-5, #6"),
            vec![number(3), number(4), key("GOH-5"), number(6)]
        );
    }

    #[test]
    fn ignores_words_and_tokens_that_are_not_closing_directives() {
        for message in [
            "docs: mention UTF-8 and GOH-3",
            "encloses GOH-3",
            "fix(scope): closes later",
            "Closes GOH-0 and GOH-999999999999999999999",
            "Closes not-an-id and TOOLONG-1",
            "Closes #0, #, #99999999999999999999999999 and #3abc",
            "Closes 3 and 4",
        ] {
            assert_eq!(parse_task_refs(message), Vec::<TaskRef>::new(), "{message}");
        }
    }
}
