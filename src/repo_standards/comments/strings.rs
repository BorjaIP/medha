use super::Language;

pub fn strip_strings(line: &str, language: Language) -> String {
    strip_line(line, language, None, &[]).0
}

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
