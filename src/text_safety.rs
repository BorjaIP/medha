//! Text safety (`docs/protocol.md`, "Text safety"; Obsidian parity INV-16).
//!
//! Obsidian reads a bare `<word>` as an unclosed HTML tag and stops rendering
//! everything below it, so every tag-like token outside inline code is wrapped
//! in backticks. The scanner is a hand-written equivalent of the awk program in
//! `scripts/medha-log.sh`:
//!
//! ```text
//! /<\/?[A-Za-z][A-Za-z0-9._:-]*([ \t][^<>`]*)?\/?>/
//! ```

/// Wrap every tag-like token found outside inline code in backticks.
///
/// Idempotent: `safe_text(&safe_text(s)) == safe_text(s)`. Leaves `a < b`,
/// `I <3 this`, `<% x %>`, autolinks and text already in backticks alone. With
/// an odd number of backticks the unmatched tail counts as inline code.
#[must_use]
pub fn safe_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for (index, segment) in input.split('`').enumerate() {
        if index > 0 {
            out.push('`');
        }
        if index % 2 == 0 {
            wrap_segment(segment, &mut out);
        } else {
            out.push_str(segment);
        }
    }
    out
}

/// Whether `input` has a tag-like token outside inline code: what `safe_text` would wrap.
#[must_use]
pub fn has_bare_tag(input: &str) -> bool {
    input.split('`').step_by(2).any(|segment| {
        segment
            .bytes()
            .enumerate()
            .any(|(at, byte)| byte == b'<' && tag_end(segment.as_bytes(), at).is_some())
    })
}

fn wrap_segment(segment: &str, out: &mut String) {
    let bytes = segment.as_bytes();
    let mut cursor = 0;
    // Start of the text not yet copied to `out`.
    let mut copied = 0;
    while cursor < bytes.len() {
        if bytes[cursor] == b'<'
            && let Some(end) = tag_end(bytes, cursor)
        {
            out.push_str(&segment[copied..cursor]);
            out.push('`');
            out.push_str(&segment[cursor..end]);
            out.push('`');
            cursor = end;
            copied = end;
            continue;
        }
        cursor += 1;
    }
    out.push_str(&segment[copied..]);
}

fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-')
}

/// The end (exclusive) of the tag that starts at `start` (a `<`), if there is one.
fn tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start + 1;
    if bytes.get(at) == Some(&b'/') {
        at += 1;
    }
    if !bytes.get(at)?.is_ascii_alphabetic() {
        return None;
    }
    at += 1;
    while bytes.get(at).copied().is_some_and(is_name_byte) {
        at += 1;
    }
    match bytes.get(at)? {
        b'>' => Some(at + 1),
        b'/' if bytes.get(at + 1) == Some(&b'>') => Some(at + 2),
        b' ' | b'\t' => {
            // Attributes: everything up to the next `<`, `>` or backtick, which
            // must be the closing `>`. A `/` inside is covered by the run.
            let run_end = bytes[at + 1..]
                .iter()
                .position(|b| matches!(b, b'<' | b'>' | b'`'))
                .map_or(bytes.len(), |offset| at + 1 + offset);
            (bytes.get(run_end) == Some(&b'>')).then_some(run_end + 1)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::safe_text;

    #[test]
    fn wraps_tags_and_leaves_the_rest() {
        let cases = [
            (
                "worktree at <branch-name> ready",
                "worktree at `<branch-name>` ready",
            ),
            ("close </x> here", "close `</x>` here"),
            ("use <a href=\"x\"> link", "use `<a href=\"x\">` link"),
            ("a <br/> b", "a `<br/>` b"),
            ("keep `<name>` as is", "keep `<name>` as is"),
            ("in `<a>` and <b> done", "in `<a>` and `<b>` done"),
            ("x <a> `y <b>", "x `<a>` `y <b>"),
            ("if a < b then", "if a < b then"),
            ("I <3 this", "I <3 this"),
            (
                "see <https://example.com> now",
                "see <https://example.com> now",
            ),
            ("mail <user@example.com> now", "mail <user@example.com> now"),
            ("tpl <% x %> end", "tpl <% x %> end"),
            ("", ""),
            ("<a", "<a"),
            ("<a href='x'", "<a href='x'"),
        ];
        for (input, want) in cases {
            assert_eq!(safe_text(input), want, "input {input:?}");
            assert_eq!(safe_text(want), want, "idempotent on {want:?}");
        }
    }

    #[test]
    fn bare_tags_are_the_ones_safe_text_wraps() {
        use super::has_bare_tag;
        assert!(has_bare_tag("at <branch-name> ready"));
        assert!(has_bare_tag("x `y` <b>"));
        assert!(!has_bare_tag("keep `<name>` as is"));
        assert!(!has_bare_tag("if a < b then"));
        assert!(!has_bare_tag("x `y <b>"));
    }

    #[test]
    fn multibyte_text_survives() {
        assert_eq!(safe_text("café <b> · ñ"), "café `<b>` · ñ");
    }
}
