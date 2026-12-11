//! Which lines of a source file are comments.
//!
//! Strings are blanked before the text is read, so a `//` inside a URL or a `#` inside a
//! quoted path is not a comment. Documentation is not a comment: `///`, `//!`, `/**` and
//! `/*!` are what a reader of the public surface is meant to see, and the ratchet leaves
//! them alone. Tool directives (`#![...]`, `noqa`, `eslint-`, `//go:`, an SPDX line) are
//! instructions to a machine, so they are not comments either.

use std::path::Path;

/// The languages the ratchet reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    JavaScript,
    Python,
    Shell,
}

impl Language {
    /// The language of a path, by extension, or `None` for anything else.
    pub fn of(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "rs" => Some(Self::Rust),
            "js" => Some(Self::JavaScript),
            "py" => Some(Self::Python),
            "sh" => Some(Self::Shell),
            _ => None,
        }
    }

    fn curly(self) -> bool {
        matches!(self, Self::Rust | Self::JavaScript)
    }

    fn quotes(self) -> &'static [char] {
        match self {
            Self::Rust => &['"'],
            Self::JavaScript => &['"', '\'', '`'],
            Self::Python | Self::Shell => &['"', '\''],
        }
    }
}

const ALLOWED: [&str; 12] = [
    "#!",
    "noqa",
    "type:",
    "pylint:",
    "eslint-",
    "prettier-",
    "@ts-",
    "istanbul",
    "@vitest",
    "@jest",
    "//go:",
    "spdx-license-identifier",
];

fn allowed(text: &str) -> bool {
    let lower = text.to_lowercase();
    ALLOWED.iter().any(|needle| lower.contains(needle))
}

/// The line with the contents of every string literal removed, quotes kept.
pub fn strip_strings(line: &str, language: Language) -> String {
    let quotes = language.quotes();
    let mut out = String::with_capacity(line.len());
    let mut open: Option<char> = None;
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
    out
}

/// The 1-based numbers of the lines that are comments.
pub fn comment_lines(text: &str, language: Language) -> Vec<usize> {
    let mut found = Vec::new();
    let mut block = false;
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if block {
            found.push(number);
            block = !line.contains("*/");
            continue;
        }
        let code = strip_strings(line, language);
        if language.curly() {
            if let Some(rest) = code.strip_prefix("/*") {
                let document = code.starts_with("/**") || code.starts_with("/*!");
                if !document {
                    found.push(number);
                }
                let rest = if document {
                    rest.strip_prefix('*').unwrap_or(rest)
                } else {
                    rest
                };
                block = !rest.contains("*/");
                continue;
            }
            if language == Language::Rust && (code.starts_with("///") || code.starts_with("//!")) {
                continue;
            }
            if let Some(offset) = code.find("//")
                && !allowed(&code[offset..])
            {
                found.push(number);
            }
            continue;
        }
        if code.starts_with('#') {
            if !allowed(&code) {
                found.push(number);
            }
            continue;
        }
        if let Some(offset) = code.find(" #")
            && !allowed(&code[offset..])
        {
            found.push(number);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documentation_and_directives_are_not_comments() {
        let rust = "/// docs\n//! inner\n// note\n/*! inner */\nfn f() {}\n";
        assert_eq!(comment_lines(rust, Language::Rust), vec![3]);
        let python = "#!/usr/bin/env python3\n# noqa: E501\n# note\n";
        assert_eq!(comment_lines(python, Language::Python), vec![3]);
        let shell = "#!/usr/bin/env bash\n# note\n";
        assert_eq!(comment_lines(shell, Language::Shell), vec![2]);
    }

    #[test]
    fn a_string_that_looks_like_a_comment_is_not_one() {
        let rust = "let url = \"http://example.com\";\n";
        assert!(comment_lines(rust, Language::Rust).is_empty());
        let shell = "echo \"a # b\"\n";
        assert!(comment_lines(shell, Language::Shell).is_empty());
        let trailing = "let x = 1; // why\n";
        assert_eq!(comment_lines(trailing, Language::Rust), vec![1]);
    }

    #[test]
    fn a_block_is_counted_line_by_line() {
        let text = "/*\n * why\n */\nfn f() {}\n";
        assert_eq!(comment_lines(text, Language::Rust), vec![1, 2, 3]);
    }

    #[test]
    fn a_rust_lifetime_survives_the_stripper() {
        let text = "fn f<'a>(x: &'a str) -> &'a str { x }\n";
        assert_eq!(strip_strings(text, Language::Rust), text);
    }
}
