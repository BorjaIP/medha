/// Lower-case words between single spaces, so that case, punctuation and line
/// wrapping never decide whether two sentences are the same one.
#[must_use]
pub fn normalize_words(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_punctuation() || c.is_whitespace() {
                ' '
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The word after `outcome ` in a Run line: `passed`, `failed`, `budget-stop` or `aborted`.
pub(super) fn outcome_of(run: &str) -> Option<&str> {
    const WORDS: [&str; 4] = ["passed", "failed", "budget-stop", "aborted"];
    run.match_indices("outcome").find_map(|(at, word)| {
        let rest = &run[at + word.len()..];
        let after = rest.trim_start_matches([' ', '\t']);
        if after.len() == rest.len() {
            return None;
        }
        WORDS.into_iter().find(|w| after.starts_with(w))
    })
}

/// `sha:<hex>` token of a Run line.
pub(crate) fn sha_of(run: &str) -> Option<&str> {
    run.split([' ', '\t'])
        .find_map(|token| token.strip_prefix("sha:"))
        .map(|hex| {
            let end = hex
                .bytes()
                .position(|b| !matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                .unwrap_or(hex.len());
            &hex[..end]
        })
        .filter(|hex| !hex.is_empty())
}

/// Commit-looking tokens (7 to 40 lower-case hex digits) of a Trace value.
pub(crate) fn hexes_of(trace: &str) -> Vec<&str> {
    trace
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| {
            (7..=40).contains(&token.len())
                && token
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizing_ignores_case_punctuation_and_spacing() {
        assert_eq!(
            normalize_words("  Title of ADD-EXPORT. "),
            "title of add export"
        );
        assert_eq!(normalize_words("   "), "");
        assert_eq!(normalize_words("a\n b"), "a b");
    }

    #[test]
    fn verdict_tokens() {
        let run = "started 2026-10-09 10:00 · outcome failed · sha:abc1234 · diff:+1";
        assert_eq!(outcome_of(run), Some("failed"));
        assert_eq!(sha_of(run), Some("abc1234"));
        assert_eq!(outcome_of("outcome  budget-stop"), Some("budget-stop"));
        assert_eq!(outcome_of("no verdict here"), None);
        assert_eq!(sha_of("started x"), None);
        assert_eq!(
            hexes_of("commit abc1234, def56789 and nothex1"),
            vec!["abc1234", "def56789"]
        );
    }
}
