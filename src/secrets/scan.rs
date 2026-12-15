const CLEAN_LIMIT: usize = 48;

pub(super) type Matcher = fn(&str, usize) -> Option<usize>;

pub(super) fn clean(slice: &str) -> String {
    let trimmed = slice.trim_matches([' ', '\t']);
    if trimmed.chars().count() > CLEAN_LIMIT {
        let head: String = trimmed.chars().take(CLEAN_LIMIT).collect();
        format!("{head}...")
    } else {
        trimmed.to_string()
    }
}

pub(super) fn is_word_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

pub(super) fn is_dotted_word_char(byte: u8) -> bool {
    is_word_char(byte) || byte == b'.'
}

pub(super) fn is_ident_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

pub(super) fn lead(
    text: &str,
    at: usize,
    in_class: fn(u8) -> bool,
    body: Matcher,
) -> Option<usize> {
    let mut best = if at == 0 { body(text, 0) } else { None };
    if let Some(ch) = text.get(at..).and_then(|rest| rest.chars().next())
        && !(ch.is_ascii() && in_class(ch as u8))
    {
        let after = at + ch.len_utf8();
        best = best.max(body(text, after));
    }
    best
}

pub(super) fn trail(text: &str, end: usize, in_class: fn(u8) -> bool) -> Option<usize> {
    match text.get(end..)?.chars().next() {
        None => Some(end),
        Some(ch) if !(ch.is_ascii() && in_class(ch as u8)) => Some(end + ch.len_utf8()),
        Some(_) => None,
    }
}

pub(super) fn starts_with_at(text: &str, at: usize, needle: &str) -> bool {
    text.as_bytes()
        .get(at..)
        .is_some_and(|rest| rest.starts_with(needle.as_bytes()))
}

pub(super) fn run_end(text: &str, at: usize, in_class: impl Fn(u8) -> bool) -> usize {
    let bytes = text.as_bytes();
    let mut end = at;
    while bytes.get(end).copied().is_some_and(&in_class) {
        end += 1;
    }
    end
}

pub(super) fn find(text: &str, matcher: Matcher) -> Option<(usize, usize)> {
    text.char_indices()
        .map(|(at, _)| at)
        .chain(std::iter::once(text.len()))
        .find_map(|at| matcher(text, at).map(|end| (at, end)))
}
