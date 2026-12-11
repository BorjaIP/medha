//! Reading a review body: what counts as a finding, the id it keeps, and the
//! answer a person or an agent wrote for it.

use crate::lock;

/// The marker a review comment carries when `config.md` names none.
pub(crate) const DEFAULT_MARKER: &str = "pr-agent:review:full";

/// One finding: its stable id, the text a person reads, and the answer already
/// written for it, when there is one.
#[derive(Debug, Clone)]
pub(crate) struct Row {
    pub id: String,
    pub text: String,
    pub disposition: Option<String>,
}

/// The marker `config.md` names, or [`DEFAULT_MARKER`].
pub(crate) fn review_marker(text: &str) -> String {
    for raw in text.trim_start_matches('\u{feff}').lines() {
        if raw.starts_with([' ', '\t']) {
            continue;
        }
        let item = raw.split(" #").next().unwrap_or("").trim();
        if item.is_empty() || item.starts_with('#') || item == "---" {
            continue;
        }
        if let Some(value) = item.strip_prefix("review:") {
            let value = value.trim().trim_matches(['"', '\'']);
            if !value.is_empty() {
                return value.to_owned();
            }
        }
    }
    DEFAULT_MARKER.to_owned()
}

/// A bullet (`- `, `* `) or a table row (`|`): a line that merely opens with a
/// bold segment is prose, not a finding.
fn bullet(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with('|') || line.starts_with("- ") || line.starts_with("* ")
}

fn bold(text: &str) -> bool {
    match text.split_once("**") {
        Some((_, rest)) => rest
            .split_once("**")
            .is_some_and(|(inner, _)| !inner.trim().is_empty()),
        None => false,
    }
}

/// A bullet or table row with the Markdown removed and its whitespace collapsed.
fn plain(line: &str) -> String {
    let line = line.trim_start();
    let text = if line.starts_with('|') {
        line.replace('|', " ")
    } else {
        line.trim_start_matches(['-', '*', '+', '>', ' '])
            .to_owned()
    };
    let text = text.replace("**", " ").replace('`', " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The id a finding keeps while its text does not change.
pub(crate) fn id_of(text: &str) -> String {
    lock::sha256_hex(text.as_bytes()).chars().take(8).collect()
}

/// Every finding of a review body, in order and without duplicates.
pub(crate) fn findings_of(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim_start();
        if !bullet(trimmed) || !bold(trimmed) {
            continue;
        }
        let text = plain(trimmed);
        if text.is_empty() || out.contains(&text) {
            continue;
        }
        out.push(text);
    }
    out
}

/// A written answer: `fixed by <sha>`, or `refused: <one line>`.
pub(crate) fn disposition_ok(raw: &str) -> bool {
    let raw = raw.trim();
    if let Some(sha) = raw.strip_prefix("fixed by ") {
        let sha = sha.trim();
        (7..=40).contains(&sha.len()) && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    } else if let Some(reason) = raw.strip_prefix("refused:") {
        !reason.trim().is_empty()
    } else {
        false
    }
}

/// The rows of a findings file, as written.
pub(crate) fn rows_of(text: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut pending: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(id) = trimmed
            .strip_prefix("<!-- id ")
            .and_then(|rest| rest.strip_suffix("-->"))
        {
            pending = Some(id.trim().to_owned());
            continue;
        }
        let Some(id) = pending.take() else { continue };
        if let Some(text) = trimmed.strip_prefix("- [ ] ") {
            rows.push(Row {
                id,
                text: text.trim().to_owned(),
                disposition: None,
            });
        } else if let Some(raw) = trimmed
            .strip_prefix("- [x] ")
            .or_else(|| trimmed.strip_prefix("- [X] "))
        {
            rows.push(Row {
                id,
                text: raw.trim().to_owned(),
                disposition: Some(raw.trim().to_owned()),
            });
        } else {
            rows.push(Row {
                id,
                text: trimmed.to_owned(),
                disposition: None,
            });
        }
    }
    rows
}

pub(crate) fn render(pr: u64, rows: &[Row], open: usize) -> String {
    let mut out = format!("# Findings · PR {pr} · {open} open\n");
    for row in rows {
        out.push_str(&format!("\n<!-- id {} -->\n", row.id));
        match &row.disposition {
            Some(raw) => out.push_str(&format!("- [x] {raw}\n")),
            None => out.push_str(&format!("- [ ] {}\n", row.text)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_is_configuration_and_defaults() {
        assert_eq!(review_marker("vault: /v\n"), DEFAULT_MARKER);
        assert_eq!(
            review_marker("vault: /v\nreview: human:review  # our own\n"),
            "human:review"
        );
        assert_eq!(
            review_marker("delivery:\n  review: no\n"),
            DEFAULT_MARKER,
            "an indented key belongs to another section"
        );
    }

    #[test]
    fn a_finding_is_a_bullet_or_row_with_a_bold_segment() {
        let body = "**Verdict:** neutral\n\n- **a.rs:1** — one\n| **b.rs** | two |\n- plain\n";
        assert_eq!(findings_of(body), vec!["a.rs:1 — one", "b.rs two"]);
    }

    #[test]
    fn an_id_follows_the_text_and_survives_a_re_serialisation() {
        assert_eq!(id_of("same text"), id_of("same text"));
        assert_ne!(id_of("same text"), id_of("same text."));
        assert_eq!(id_of("same text").len(), 8);
    }

    #[test]
    fn only_the_two_answers_count_as_a_disposition() {
        assert!(disposition_ok("fixed by abc1234"));
        assert!(disposition_ok("refused: it is the documented shape"));
        assert!(!disposition_ok("fixed"));
        assert!(!disposition_ok("fixed by HEAD"));
        assert!(!disposition_ok("refused:"));
        assert!(!disposition_ok("done"));
    }
}
