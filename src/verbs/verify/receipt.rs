pub(crate) fn without_receipt(run: &str) -> String {
    run.split(" · ")
        .filter(|part| {
            !(part.starts_with("outcome ")
                || part.starts_with("sha:")
                || part.starts_with("diff:")
                || part.starts_with("confidence ")
                || part.starts_with("checks:")
                || part.starts_with("manual:")
                || part.starts_with("boundary:"))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(crate) fn with_confidence(run: &str, confidence: u8) -> String {
    let mut parts: Vec<String> = run
        .split(" · ")
        .filter(|part| !part.starts_with("confidence "))
        .map(str::to_owned)
        .collect();
    let at = parts
        .iter()
        .position(|part| part.starts_with("diff:"))
        .map(|at| at + 1)
        .or_else(|| parts.iter().position(|part| part.starts_with("boundary:")))
        .unwrap_or(parts.len());
    parts.insert(at, format!("confidence {confidence}"));
    parts.join(" · ")
}

pub(crate) fn with_ended(run: &str, ended: &str) -> String {
    let mut parts: Vec<String> = run
        .split(" · ")
        .filter(|part| !part.trim_start().starts_with("ended"))
        .map(str::to_owned)
        .collect();
    let open = parts
        .iter()
        .position(|part| part.starts_with("started ") || part.starts_with("verified "));
    let segment = format!("ended {ended}");
    match open {
        Some(at) => parts.insert(at + 1, segment),
        None => parts.push(segment),
    }
    parts.join(" · ")
}

pub(crate) fn run_is_open(run: &str) -> bool {
    !run.split(" · ").any(|part| {
        part.trim()
            .strip_prefix("ended ")
            .is_some_and(|when| when.trim_start().starts_with(|c: char| c.is_ascii_digit()))
    })
}

pub(crate) fn receipt_of(
    sha_token: &str,
    diff: Option<&str>,
    confidence: u8,
    offending: &[String],
    checks: Option<&str>,
) -> String {
    let mut receipt = format!(" · {sha_token}");
    if let Some(diff) = diff {
        receipt.push_str(&format!(" · {diff}"));
    }
    receipt.push_str(&format!(" · confidence {confidence}"));
    if let Some(checks) = checks {
        receipt.push_str(&format!(" · checks:{checks}"));
    }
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

    #[test]
    fn the_end_goes_right_after_the_start() {
        let run = "started 2026-12-07 09:00 · repo acme · outcome passed";
        assert_eq!(
            with_ended(run, "2026-12-07 10:30"),
            "started 2026-12-07 09:00 · ended 2026-12-07 10:30 · repo acme · outcome passed"
        );
    }

    #[test]
    fn an_earlier_end_is_replaced_not_repeated() {
        let run = "started 2026-12-07 09:00 · ended 2026-12-07 09:40 · repo acme";
        assert_eq!(
            with_ended(run, "2026-12-07 10:30"),
            "started 2026-12-07 09:00 · ended 2026-12-07 10:30 · repo acme"
        );
    }

    #[test]
    fn a_run_closes_on_a_date_or_a_bare_time() {
        assert!(run_is_open(
            "started 2026-12-10 02:10 · ended · branch main"
        ));
        assert!(!run_is_open(
            "started 2026-12-10 02:10 · ended 2026-12-10 03:00"
        ));
        assert!(!run_is_open(
            "started 2026-12-11 01:33 · ended 01:56 · outcome passed"
        ));
    }

    #[test]
    fn the_confidence_is_rewritten_where_the_protocol_puts_it() {
        assert_eq!(
            with_confidence(
                "verified 2026-12-10 09:12 · outcome passed · sha:s · diff:+1/-0,1f · confidence 65",
                100
            ),
            "verified 2026-12-10 09:12 · outcome passed · sha:s · diff:+1/-0,1f · confidence 100"
        );
        assert_eq!(
            with_confidence("outcome passed · confidence 65 · boundary: a.md", 40),
            "outcome passed · confidence 40 · boundary: a.md"
        );
        assert_eq!(
            with_confidence("outcome passed · sha:none", 75),
            "outcome passed · sha:none · confidence 75"
        );
    }

    #[test]
    fn a_line_with_no_start_keeps_its_shape() {
        assert_eq!(
            with_ended("outcome passed · sha:none", "2026-12-07 10:30"),
            "outcome passed · sha:none · ended 2026-12-07 10:30"
        );
    }
}
