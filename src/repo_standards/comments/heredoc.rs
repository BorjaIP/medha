//! Heredoc bodies, so fixture markdown is not read as comments.
//!
//! The opener is read from the command, skipping quoted regions, and the body runs until a
//! line whose trimmed text is the delimiter. A `#` inside the body is fixture text.

pub(super) fn heredoc_opener(line: &str) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut index = 0;
    let mut quote: Option<char> = None;
    while index < chars.len() {
        let ch = chars[index];
        if let Some(open) = quote {
            if ch == open {
                quote = None;
            }
            index += 1;
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
            index += 1;
            continue;
        }
        if ch == '<' && chars.get(index + 1) == Some(&'<') {
            if chars.get(index + 2) == Some(&'<') {
                index += 3;
                continue;
            }
            if let Some((delimiter, _)) = delimiter(&chars, index + 2) {
                return Some(delimiter);
            }
        }
        index += 1;
    }
    None
}

fn delimiter(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut index = start;
    if chars.get(index) == Some(&'-') {
        index += 1;
    }
    while chars.get(index).is_some_and(|ch| ch.is_whitespace()) {
        index += 1;
    }
    let mut name = String::new();
    match chars.get(index).copied() {
        Some(quote @ ('\'' | '"')) => {
            index += 1;
            while let Some(ch) = chars.get(index).copied() {
                index += 1;
                if ch == quote {
                    break;
                }
                name.push(ch);
            }
        }
        _ => {
            while let Some(ch) = chars.get(index).copied() {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    name.push(ch);
                    index += 1;
                } else {
                    break;
                }
            }
        }
    }
    if name.is_empty() {
        None
    } else {
        Some((name, index))
    }
}
