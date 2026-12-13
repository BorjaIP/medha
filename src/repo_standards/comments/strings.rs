//! String literals, blanked before a line is read for comments.
//!
//! Contents are removed and the quotes kept, so a `//` in a URL or a `#` in a quoted path is
//! not a comment. A quote left open at the end of a line carries into the next one only where
//! a literal may span lines: shell double quotes, JavaScript quotes and template literals. There
//! a `#` on a continuation line is body text rather than a comment.

use super::Language;

/// The line with the contents of every string literal removed, quotes kept.
pub fn strip_strings(line: &str, language: Language) -> String {
    strip_line(line, language, None, &[]).0
}

/// The same, continuing a literal left open on the previous line, and the state at the end.
pub(super) fn strip_line(
    line: &str,
    language: Language,
    open: Option<char>,
    carry: &[char],
) -> (String, Option<char>) {
    let quotes = language.quotes();
    let mut out = String::with_capacity(line.len());
    let mut open = open;
    let mut escaped = false;
    for ch in line.chars() {
        if let Some(quote) = open {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == quote {
                open = None;
                out.push(ch);
            }
            continue;
        }
        out.push(ch);
        if quotes.contains(&ch) {
            open = Some(ch);
        }
    }
    if open.is_some_and(|quote| !carry.contains(&quote)) {
        open = None;
    }
    (out, open)
}
