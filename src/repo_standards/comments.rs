mod heredoc;
mod strings;

use std::path::Path;

use heredoc::heredoc_opener;
use strings::strip_line;

pub use strings::strip_strings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    JavaScript,
    Python,
    Shell,
}

impl Language {
    pub fn of(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "rs" => Some(Self::Rust),
            "js" => Some(Self::JavaScript),
            "py" => Some(Self::Python),
            "sh" => Some(Self::Shell),
            _ => None,
        }
    }

    pub(super) fn curly(self) -> bool {
        matches!(self, Self::Rust | Self::JavaScript)
    }

    pub(super) fn quotes(self) -> &'static [char] {
        match self {
            Self::Rust => &['"'],
            Self::JavaScript => &['"', '\'', '`'],
            Self::Python | Self::Shell => &['"', '\''],
        }
    }

    fn carry(self) -> &'static [char] {
        match self {
            Self::Shell => &['"'],
            Self::JavaScript => self.quotes(),
            _ => &[],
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

pub fn comment_lines(text: &str, language: Language) -> Vec<usize> {
    let carry = language.carry();
    let mut found = Vec::new();
    let mut open: Option<char> = None;
    let mut block = false;
    let mut heredoc: Option<String> = None;
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let line = raw.trim();
        if heredoc.is_some() {
            if heredoc.as_deref() == Some(line) {
                heredoc = None;
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        if block {
            found.push(number);
            block = !line.contains("*/");
            continue;
        }
        let (code, next) = strip_line(line, language, open, carry);
        open = next;
        if language.curly() {
            if let Some(rest) = code.strip_prefix("/*") {
                found.push(number);
                block = !rest.contains("*/");
                open = None;
                continue;
            }
            if let Some(offset) = code.find("//")
                && !allowed(&code[offset..])
            {
                found.push(number);
                open = None;
            }
            continue;
        }
        if code.starts_with('#') {
            if !allowed(&code) {
                found.push(number);
            }
            open = None;
            continue;
        }
        if let Some(offset) = code.find(" #")
            && !allowed(&code[offset..])
        {
            found.push(number);
            open = None;
        }
        if language == Language::Shell && open.is_none() {
            heredoc = heredoc_opener(line);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_comment_flavour_counts_and_directives_do_not() {
        let rust = "/// docs\n//! inner\n// note\n/*! inner */\n/** outer */\nfn f() {}\n";
        assert_eq!(comment_lines(rust, Language::Rust), vec![1, 2, 3, 4, 5]);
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

    #[test]
    fn a_shell_heredoc_body_is_not_a_comment() {
        let text = "cat > v.md <<'EOF'\n# atlas\n- [ ] #task\nEOF\n# note\n";
        assert_eq!(comment_lines(text, Language::Shell), vec![5]);
    }

    #[test]
    fn a_comment_sharing_the_heredoc_line_counts() {
        let text = "cat > v.md <<'EOF' # note\nbody\nEOF\n";
        assert_eq!(comment_lines(text, Language::Shell), vec![1]);
    }

    #[test]
    fn a_tab_indented_delimiter_closes_the_body() {
        let text = "cat > f <<-'EOF'\n\t# body\n\tEOF\n# note\n";
        assert_eq!(comment_lines(text, Language::Shell), vec![4]);
    }

    #[test]
    fn an_unterminated_heredoc_hides_the_rest_of_the_file() {
        let text = "cat > f <<EOF\n# body\n\n# still body\n";
        assert!(comment_lines(text, Language::Shell).is_empty());
    }

    #[test]
    fn a_heredoc_opener_inside_a_string_opens_nothing() {
        let text = "echo \"cat <<EOF\"\n# note\n";
        assert_eq!(comment_lines(text, Language::Shell), vec![2]);
    }

    #[test]
    fn a_literal_left_open_hides_the_hash_below_it() {
        let text = "same x \"# Log\n## heading\n- item\n\"; check y\n# note\n";
        assert_eq!(comment_lines(text, Language::Shell), vec![5]);
    }

    #[test]
    fn a_comment_after_the_closing_quote_counts() {
        let text = "same x \"# Log\n## heading\n\" # note\n";
        assert_eq!(comment_lines(text, Language::Shell), vec![3]);
    }

    #[test]
    fn an_unterminated_literal_hides_the_rest_of_the_file() {
        let text = "echo \"open\n# body\n\n# still body\n";
        assert!(comment_lines(text, Language::Shell).is_empty());
    }

    #[test]
    fn a_single_quote_does_not_carry_in_shell() {
        let text = "echo don't\n# note\n";
        assert_eq!(comment_lines(text, Language::Shell), vec![2]);
    }

    #[test]
    fn a_javascript_template_literal_spans_lines() {
        let text = "const t = `\n# body\n`;\n// note\n";
        assert_eq!(comment_lines(text, Language::JavaScript), vec![4]);
    }
}
