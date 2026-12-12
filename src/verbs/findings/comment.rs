//! Reading a review body: what counts as a finding, the id it keeps, and the
//! answer a person or an agent wrote for it.

use crate::lock;

/// One finding: its stable id, the text a person reads, and the answer already
/// written for it, when there is one.
#[derive(Debug, Clone)]
pub(crate) struct Row {
    pub id: String,
    pub text: String,
    pub disposition: Option<String>,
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
        let Some(id) = pending.clone() else { continue };
        let (text, disposition) = if let Some(text) = trimmed.strip_prefix("- [ ] ") {
            (text.trim(), None)
        } else if let Some(raw) = trimmed
            .strip_prefix("- [x] ")
            .or_else(|| trimmed.strip_prefix("- [X] "))
        {
            (raw.trim(), Some(raw.trim().to_owned()))
        } else {
            continue;
        };
        pending = None;
        rows.push(Row {
            id,
            text: text.to_owned(),
            disposition,
        });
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

    #[test]
    fn a_line_between_a_marker_and_its_row_is_not_a_finding() {
        let text = "<!-- id aa11 -->\n\n- [x] fixed by abc1234\n\
                    <!-- id bb22 -->\nnote while answering\n- [ ] still open\n";
        let rows = rows_of(text);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0].id, "aa11");
        assert_eq!(rows[0].disposition.as_deref(), Some("fixed by abc1234"));
        assert_eq!(rows[1].id, "bb22");
        assert_eq!(rows[1].text, "still open");
        assert!(rows[1].disposition.is_none());
    }
}
