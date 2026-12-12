//! The redaction passes: `key=value` pairs first, then long opaque tokens.

use super::scan::{Matcher, find, is_dotted_word_char, run_end};

/// Pass 1: the end of a `key=value` token starting at `at`, if one does.
fn assignment_token(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if !bytes
        .get(at)
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
    {
        return None;
    }
    let key_end = run_end(text, at, is_dotted_word_char);
    if bytes.get(key_end) != Some(&b'=') {
        return None;
    }
    let value_end = run_end(text, key_end + 1, |b| b != b' ' && b != b'\t' && b != b'`');
    (value_end > key_end + 1).then_some(value_end)
}

fn redact_assignment(token: &str) -> String {
    let Some(eq) = token.find('=') else {
        return token.to_string();
    };
    let (key, value) = (&token[..eq], &token[eq + 1..]);
    if value.is_empty() || value.contains(['\\', '<', '>', '"', '`', '@']) {
        return token.to_string();
    }
    let lowered = key.to_ascii_lowercase();
    let secret_name = [
        "token",
        "secret",
        "pass",
        "pwd",
        "key",
        "auth",
        "cookie",
        "session",
        "credential",
    ]
    .iter()
    .any(|word| lowered.contains(word));
    if secret_name && value.chars().count() >= 4 {
        return format!("{key}=[redacted]");
    }
    if value.contains('/') {
        return token.to_string();
    }
    if value
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b':' | b'%' | b'-'))
        || value.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return token.to_string();
    }
    if value.chars().count() >= 12
        && value.bytes().any(|b| b.is_ascii_alphabetic())
        && value.bytes().any(|b| b.is_ascii_digit())
    {
        return format!("{key}=[redacted]");
    }
    token.to_string()
}

/// Pass 2: the end of an opaque token `[A-Za-z0-9][A-Za-z0-9+_=.-]{19,}`.
fn opaque_token(text: &str, at: usize) -> Option<usize> {
    if !text
        .as_bytes()
        .get(at)
        .is_some_and(u8::is_ascii_alphanumeric)
    {
        return None;
    }
    let end = run_end(text, at + 1, |b| {
        b.is_ascii_alphanumeric() || matches!(b, b'+' | b'_' | b'=' | b'.' | b'-')
    });
    (end - at >= 20).then_some(end)
}

fn redact_opaque(token: &str) -> String {
    let trimmed = token.trim_matches(['.', '_', '+', '=', '-']);
    let bytes = trimmed.as_bytes();
    let keep = trimmed.len() < 20
        || !bytes.iter().any(u8::is_ascii_digit)
        || !bytes.iter().any(u8::is_ascii_alphabetic)
        || bytes.iter().all(u8::is_ascii_hexdigit)
        || starts_with_date(bytes);
    if keep {
        token.to_string()
    } else {
        "[redacted]".to_string()
    }
}

/// `^[0-9]{4}-[0-9]{2}-[0-9]{2}`
fn starts_with_date(bytes: &[u8]) -> bool {
    bytes.len() >= 10
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit)
}

/// Replace every match of `matcher` with `replace(match)`, left to right.
fn replace_all(text: &str, matcher: Matcher, replace: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((start, end)) = find(rest, matcher) {
        if end == start {
            break;
        }
        out.push_str(&rest[..start]);
        out.push_str(&replace(&rest[start..end]));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Redact one line: `key=value` pairs first, then long opaque tokens.
/// Returns the new line and whether anything changed.
#[must_use]
pub fn redact_line(line: &str) -> (String, bool) {
    let after_pairs = replace_all(line, assignment_token, redact_assignment);
    let redacted = replace_all(&after_pairs, opaque_token, redact_opaque);
    let changed = redacted != line;
    (redacted, changed)
}

/// Redact a block line by line, keeping each line's own ending and whether the
/// block ends with a newline.
#[must_use]
pub fn redact_block(block: &str) -> (String, bool) {
    let mut out = String::with_capacity(block.len());
    let mut changed = false;
    for piece in block.split_inclusive('\n') {
        let (content, eol) = match piece.strip_suffix("\r\n") {
            Some(content) => (content, "\r\n"),
            None => match piece.strip_suffix('\n') {
                Some(content) => (content, "\n"),
                None => (piece, ""),
            },
        };
        let (redacted, line_changed) = redact_line(content);
        changed |= line_changed;
        out.push_str(&redacted);
        out.push_str(eol);
    }
    (out, changed)
}
