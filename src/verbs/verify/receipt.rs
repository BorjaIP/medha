//! The receipt a verification appends to the **Run:** line, and the one it replaces.

/// The Run line without an earlier verification: its outcome, `sha:`, `diff:`, the
/// confidence and the boundary.
pub(crate) fn without_receipt(run: &str) -> String {
    run.split(" · ")
        .filter(|part| {
            !(part.starts_with("outcome ")
                || part.starts_with("sha:")
                || part.starts_with("diff:")
                || part.starts_with("confidence ")
                || part.starts_with("boundary:"))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// What a verification appends: `sha:`, `diff:`, `confidence N`, then the files that
/// broke `touch::`. The confidence sits between the diff and the boundary, so a reader
/// sees what was judged before the number and what it cost after it.
pub(crate) fn receipt_of(
    sha_token: &str,
    diff: Option<&str>,
    confidence: u8,
    offending: &[String],
) -> String {
    let mut receipt = format!(" · {sha_token}");
    if let Some(diff) = diff {
        receipt.push_str(&format!(" · {diff}"));
    }
    receipt.push_str(&format!(" · confidence {confidence}"));
    if !offending.is_empty() {
        let boundary = offending
            .iter()
            .map(|path| format!(" {path}"))
            .collect::<String>();
        receipt.push_str(&format!(" · boundary:{boundary}"));
    }
    receipt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_earlier_receipt_is_dropped() {
        let run = "started 2026-12-07 09:00 · outcome failed · sha:abc1234 · diff:+1/-0,1f+dirty · confidence 40 · boundary: README.md · repo acme";
        assert_eq!(without_receipt(run), "started 2026-12-07 09:00 · repo acme");
    }
}
