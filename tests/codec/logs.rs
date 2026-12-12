use medha::ledger::{CodecError, Document, DocumentKind};

use super::TestResult;

#[test]
fn monthly_log_append_event_and_archive_with_duplicate_guard() -> TestResult {
    let input = "# Log 2026-10\n\n- 2026-10-12 08:00 · created · keep-me\n";
    let mut doc = Document::parse(input)?;
    assert_eq!(doc.kind(), DocumentKind::MonthlyLog);
    let block = "- [x] #task owner::me status::done priority::low type::chore slug::last-one\n  **Title:** Last one\n";
    doc.append_archived_task("2026-10-12 08:15", "last-one", block)?;
    let expected = concat!(
        "# Log 2026-10\n\n",
        "- 2026-10-12 08:00 · created · keep-me\n\n",
        "## 2026-10-12 08:15 · archived · last-one\n",
        "- [x] #task owner::me status::done priority::low type::chore slug::last-one\n",
        "  **Title:** Last one\n\n",
    );
    assert_eq!(doc.render(), expected);

    let err = doc
        .append_archived_task("2026-10-12 08:20", "last-one", block)
        .err()
        .ok_or("expected AlreadyArchived")?;
    assert_eq!(
        err,
        CodecError::AlreadyArchived {
            slug: "last-one".into()
        }
    );
    assert_eq!(err.exit_code(), 4);
    assert_eq!(doc.render(), expected);

    doc.append_log_event("- 2026-10-12 09:00 · done · keep-me")?;
    assert!(
        doc.render()
            .ends_with("Last one\n\n- 2026-10-12 09:00 · done · keep-me\n")
    );
    assert_eq!(doc.log_entries().len(), 3);
    Ok(())
}
