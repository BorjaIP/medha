//! Secret hygiene for text that lands in a log (`docs/protocol.md`, "Secrets").
//!
//! A hand-written, regex-free port of the awk program embedded in
//! `scripts/medha-log.sh`:
//!
//! * [`check_refusal`] decides whether text names a credential at all (the
//!   event is then dropped);
//! * [`redact_line`] and [`redact_block`] keep the receipt and lose the value.
//!
//! Every matcher takes the byte position where a match may start and returns
//! the end of the longest match there, so scanning left to right reproduces the
//! leftmost-longest semantics of the awk `match()` calls.

/// Longest slice of an offending match kept in a warning.
const CLEAN_LIMIT: usize = 48;

/// A matcher: the end of the longest match starting exactly at `at`.
type Matcher = fn(&str, usize) -> Option<usize>;

/// Trim spaces and tabs, then cut to 48 characters plus `...`.
fn clean(slice: &str) -> String {
    let trimmed = slice.trim_matches([' ', '\t']);
    if trimmed.chars().count() > CLEAN_LIMIT {
        let head: String = trimmed.chars().take(CLEAN_LIMIT).collect();
        format!("{head}...")
    } else {
        trimmed.to_string()
    }
}

fn is_word_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// `[A-Za-z0-9._-]`
fn is_dotted_word_char(byte: u8) -> bool {
    is_word_char(byte) || byte == b'.'
}

/// `[A-Za-z0-9_]`
fn is_ident_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// `(^|[^class])` followed by `body`: the leading boundary of a credential name.
///
/// Returns the end of the longest match that starts at `at`, the boundary
/// character included when there is one.
fn lead(text: &str, at: usize, in_class: fn(u8) -> bool, body: Matcher) -> Option<usize> {
    let mut best = if at == 0 { body(text, 0) } else { None };
    if let Some(ch) = text.get(at..).and_then(|rest| rest.chars().next())
        && !(ch.is_ascii() && in_class(ch as u8))
    {
        let after = at + ch.len_utf8();
        best = best.max(body(text, after));
    }
    best
}

/// `([^class]|$)`: consume one non-class character, or accept the end of text.
fn trail(text: &str, end: usize, in_class: fn(u8) -> bool) -> Option<usize> {
    match text.get(end..)?.chars().next() {
        None => Some(end),
        Some(ch) if !(ch.is_ascii() && in_class(ch as u8)) => Some(end + ch.len_utf8()),
        Some(_) => None,
    }
}

fn starts_with_at(text: &str, at: usize, needle: &str) -> bool {
    text.as_bytes()
        .get(at..)
        .is_some_and(|rest| rest.starts_with(needle.as_bytes()))
}

/// The end of the run of bytes satisfying `in_class` that starts at `at`.
fn run_end(text: &str, at: usize, in_class: impl Fn(u8) -> bool) -> usize {
    let bytes = text.as_bytes();
    let mut end = at;
    while bytes.get(end).copied().is_some_and(&in_class) {
        end += 1;
    }
    end
}

// --- credential files and paths ------------------------------------------------

fn dot_env(text: &str, at: usize) -> Option<usize> {
    lead(text, at, is_dotted_word_char, |t, p| {
        starts_with_at(t, p, ".env")
            .then(|| trail(t, p + 4, is_word_char))
            .flatten()
    })
}

fn ssh_key(text: &str, at: usize) -> Option<usize> {
    lead(text, at, is_word_char, |t, p| {
        let name = ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"]
            .into_iter()
            .find(|name| starts_with_at(t, p, name))?;
        trail(t, p + name.len(), is_word_char)
    })
}

fn credentials_json(text: &str, at: usize) -> Option<usize> {
    lead(text, at, is_word_char, |t, p| {
        starts_with_at(t, p, "credentials.json")
            .then(|| trail(t, p + 16, is_word_char))
            .flatten()
    })
}

/// `[A-Za-z0-9._/-]*\.(pem|key|p12|pfx)([^A-Za-z0-9_-]|$)`
fn key_file(text: &str, at: usize) -> Option<usize> {
    fn path_char(byte: u8) -> bool {
        is_dotted_word_char(byte) || byte == b'/'
    }
    let bytes = text.as_bytes();
    let run = run_end(text, at, path_char);
    let mut best = None;
    for (offset, byte) in bytes[at..run].iter().enumerate() {
        if *byte != b'.' {
            continue;
        }
        let dot = at + offset;
        let Some(ext) = ["pem", "key", "p12", "pfx"]
            .into_iter()
            .find(|ext| starts_with_at(text, dot + 1, ext))
        else {
            continue;
        };
        best = best.max(trail(text, dot + 1 + ext.len(), is_word_char));
    }
    best
}

fn dot_rc(text: &str, at: usize) -> Option<usize> {
    lead(text, at, is_word_char, |t, p| {
        let name = [".netrc", ".pgpass", ".npmrc"]
            .into_iter()
            .find(|name| starts_with_at(t, p, name))?;
        trail(t, p + name.len(), is_word_char)
    })
}

/// `secrets?\.(ya?ml|json|toml)` after a boundary.
fn secrets_file(text: &str, at: usize) -> Option<usize> {
    lead(text, at, is_word_char, |t, p| {
        if !starts_with_at(t, p, "secret") {
            return None;
        }
        let mut cursor = p + 6;
        if starts_with_at(t, cursor, "s") {
            cursor += 1;
        }
        if !starts_with_at(t, cursor, ".") {
            return None;
        }
        cursor += 1;
        ["yaml", "yml", "json", "toml"]
            .into_iter()
            .find(|ext| starts_with_at(t, cursor, ext))
            .map(|ext| cursor + ext.len())
    })
}

// --- provider-shaped values ----------------------------------------------------

/// `[Bb]earer[ \t]+[A-Za-z0-9._~+/-]{8,}`
fn bearer(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if !matches!(bytes.get(at), Some(b'B' | b'b')) || !starts_with_at(text, at + 1, "earer") {
        return None;
    }
    let spaces = run_end(text, at + 6, |b| b == b' ' || b == b'\t');
    if spaces == at + 6 {
        return None;
    }
    let end = run_end(text, spaces, |b| {
        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'+' | b'/' | b'-')
    });
    (end - spaces >= 8).then_some(end)
}

/// `prefix` then at least `min` bytes of `in_class`; the longest run.
fn prefixed_run(
    text: &str,
    at: usize,
    prefix: &str,
    min: usize,
    in_class: fn(u8) -> bool,
) -> Option<usize> {
    if !starts_with_at(text, at, prefix) {
        return None;
    }
    let start = at + prefix.len();
    let end = run_end(text, start, in_class);
    (end - start >= min).then_some(end)
}

fn openai_key(text: &str, at: usize) -> Option<usize> {
    prefixed_run(text, at, "sk-", 16, is_word_char)
}

fn github_token(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if !starts_with_at(text, at, "gh")
        || !matches!(bytes.get(at + 2), Some(b'p' | b'o' | b'u' | b's' | b'r'))
        || bytes.get(at + 3) != Some(&b'_')
    {
        return None;
    }
    let start = at + 4;
    let end = run_end(text, start, |b| b.is_ascii_alphanumeric());
    (end - start >= 16).then_some(end)
}

fn github_pat(text: &str, at: usize) -> Option<usize> {
    prefixed_run(text, at, "github_pat_", 20, is_ident_char)
}

fn slack_token(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if !starts_with_at(text, at, "xox")
        || !matches!(bytes.get(at + 3), Some(b'a' | b'b' | b'p' | b'r' | b's'))
        || bytes.get(at + 4) != Some(&b'-')
    {
        return None;
    }
    let start = at + 5;
    let end = run_end(text, start, |b| b.is_ascii_alphanumeric() || b == b'-');
    (end - start >= 10).then_some(end)
}

fn aws_key(text: &str, at: usize) -> Option<usize> {
    if !starts_with_at(text, at, "AKIA") {
        return None;
    }
    let bytes = text.as_bytes();
    let tail = bytes.get(at + 4..at + 20)?;
    tail.iter()
        .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        .then_some(at + 20)
}

/// `-----BEGIN[A-Z ]*PRIVATE KEY-----`
fn private_key(text: &str, at: usize) -> Option<usize> {
    const BEGIN: &str = "-----BEGIN";
    if !starts_with_at(text, at, BEGIN) {
        return None;
    }
    let start = at + BEGIN.len();
    let end = run_end(text, start, |b| b.is_ascii_uppercase() || b == b' ');
    // `PRIVATE KEY` is itself made of `[A-Z ]`, so the run must end with it.
    (text[start..end].ends_with("PRIVATE KEY") && starts_with_at(text, end, "-----"))
        .then_some(end + 5)
}

/// `eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}`
fn jwt(text: &str, at: usize) -> Option<usize> {
    if !starts_with_at(text, at, "eyJ") {
        return None;
    }
    let first_start = at + 3;
    let first_end = run_end(text, first_start, is_word_char);
    if first_end - first_start < 8 || !starts_with_at(text, first_end, ".") {
        return None;
    }
    let second_start = first_end + 1;
    let second_end = run_end(text, second_start, is_word_char);
    (second_end - second_start >= 8).then_some(second_end)
}

// --- shell-style assignment ----------------------------------------------------

/// `[A-Z][A-Z0-9_]*(TOKEN|SECRET|...)=[^ \t`]+` after a boundary.
fn secret_assignment(text: &str, at: usize) -> Option<usize> {
    lead(text, at, is_ident_char, |t, p| {
        const SUFFIXES: [&str; 7] = [
            "TOKEN",
            "SECRET",
            "PASSWORD",
            "PASSWD",
            "API_KEY",
            "ACCESS_KEY",
            "PRIVATE_KEY",
        ];
        let bytes = t.as_bytes();
        if !bytes.get(p).is_some_and(u8::is_ascii_uppercase) {
            return None;
        }
        let name_end = run_end(t, p, |b| {
            b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'
        });
        let name = &t[p..name_end];
        let named = SUFFIXES
            .iter()
            .any(|suffix| name.len() > suffix.len() && name.ends_with(suffix));
        if !named || bytes.get(name_end) != Some(&b'=') {
            return None;
        }
        let value_start = name_end + 1;
        let value_end = run_end(t, value_start, |b| b != b' ' && b != b'\t' && b != b'`');
        (value_end > value_start).then_some(value_end)
    })
}

/// The first rule, in the order of the awk program, that matches somewhere.
const REFUSAL_RULES: [Matcher; 15] = [
    dot_env,
    ssh_key,
    credentials_json,
    key_file,
    dot_rc,
    secrets_file,
    bearer,
    openai_key,
    github_token,
    github_pat,
    slack_token,
    aws_key,
    private_key,
    jwt,
    secret_assignment,
];

/// The leftmost-longest match of `matcher` in `text`, as a byte range.
fn find(text: &str, matcher: Matcher) -> Option<(usize, usize)> {
    text.char_indices()
        .map(|(at, _)| at)
        .chain(std::iter::once(text.len()))
        .find_map(|at| matcher(text, at).map(|end| (at, end)))
}

/// `Some(offending text)` when `text` names a credential file or carries a
/// secret-bearing value; the text is then not worth logging.
#[must_use]
pub fn check_refusal(text: &str) -> Option<String> {
    REFUSAL_RULES
        .iter()
        .find_map(|rule| find(text, *rule))
        .map(|(start, end)| clean(&text[start..end]))
}

// --- redaction -----------------------------------------------------------------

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_credential_files_and_values() {
        let cases = [
            ("read the .env before deploying", ".env"),
            ("see .env", ".env"),
            ("copied ~/.ssh/id_rsa to the box", "/id_rsa"),
            ("loaded credentials.json at boot", "credentials.json"),
            ("cert /etc/ssl/site.pem expired", "/etc/ssl/site.pem"),
            ("exported HASS_TOKEN=abc123def", "HASS_TOKEN=abc123def"),
            ("uses .netrc now", ".netrc"),
            ("see secrets.yaml for it", "secrets.yaml"),
            ("Bearer abcdefgh12345", "Bearer abcdefgh12345"),
            ("key sk-abcdefghijklmnopqrstu", "sk-abcdefghijklmnopqrstu"),
            ("tok ghp_abcdefghijklmnopqrstu", "ghp_abcdefghijklmnopqrstu"),
            ("AKIAABCDEFGHIJKLMNOP end", "AKIAABCDEFGHIJKLMNOP"),
            (
                "-----BEGIN RSA PRIVATE KEY-----",
                "-----BEGIN RSA PRIVATE KEY-----",
            ),
            (
                "jwt eyJhbGciOiJIUzI.abcdefghij",
                "eyJhbGciOiJIUzI.abcdefghij",
            ),
        ];
        for (text, want) in cases {
            assert_eq!(check_refusal(text).as_deref(), Some(want), "text {text:?}");
        }
    }

    #[test]
    fn lets_ordinary_text_through() {
        for text in [
            "merged as 3f2a9b1 after CI",
            "the environment is fine",
            "my.envelope",
            "TOKEN=abc",
            "id_rsa_pub_note",
            "a keyboard.keyboard",
            "Bearer short",
        ] {
            assert_eq!(check_refusal(text), None, "text {text:?}");
        }
    }

    #[test]
    fn long_offenders_are_cut() {
        let text = format!("x sk-{}", "a".repeat(80));
        let offender = check_refusal(&text).unwrap_or_default();
        assert_eq!(offender.chars().count(), 51);
        assert!(offender.ends_with("..."));
    }

    #[test]
    fn redacts_pairs_and_opaque_tokens() {
        let cases = [
            ("api_key=7f3Kq9Pp stored", "api_key=[redacted] stored"),
            (
                "deploy key 4f9aQ2wE7rT1yU6iO3pA8sD5 rejected",
                "deploy key [redacted] rejected",
            ),
            ("merged as 3f2a9b1 after CI", "merged as 3f2a9b1 after CI"),
            ("path=/usr/local/bin", "path=/usr/local/bin"),
            ("size=12345", "size=12345"),
            ("name=Abcdefgh1234x", "name=[redacted]"),
            (
                "at 2026-10-14T10:00:00Z-abc12345678",
                "at 2026-10-14T10:00:00Z-abc12345678",
            ),
            ("mail=a@b.com", "mail=a@b.com"),
        ];
        for (input, want) in cases {
            let (got, changed) = redact_line(input);
            assert_eq!(got, want, "input {input:?}");
            assert_eq!(changed, got != input);
        }
    }

    #[test]
    fn block_keeps_endings() {
        let block = "  **Trace:** token 4f9aQ2wE7rT1yU6iO3pA8sD5 in the run\r\n  **Title:** Leaky";
        let (out, changed) = redact_block(block);
        assert!(changed);
        assert_eq!(
            out,
            "  **Trace:** token [redacted] in the run\r\n  **Title:** Leaky"
        );
        let (same, changed) = redact_block("a\nb\n");
        assert!(!changed);
        assert_eq!(same, "a\nb\n");
    }
}
