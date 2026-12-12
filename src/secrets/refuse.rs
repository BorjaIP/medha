//! The refusal rules: text that names a credential is not worth logging.

use super::scan::{
    Matcher, clean, find, is_dotted_word_char, is_ident_char, is_word_char, lead, run_end,
    starts_with_at, trail,
};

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

/// `Some(offending text)` when `text` names a credential file or carries a
/// secret-bearing value; the text is then not worth logging.
#[must_use]
pub fn check_refusal(text: &str) -> Option<String> {
    REFUSAL_RULES
        .iter()
        .find_map(|rule| find(text, *rule))
        .map(|(start, end)| clean(&text[start..end]))
}
