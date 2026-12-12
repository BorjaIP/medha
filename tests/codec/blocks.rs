use medha::ledger::{BlockKind, Document, NewTask};

use super::{HEAD, TestResult};

#[test]
fn append_block_respects_canonical_slot_order_and_continuation_lines() -> TestResult {
    let input = concat!(
        "---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n",
        "- [ ] #task owner::agent status::in-progress priority::high type::feature slug::t\n",
        "  **Title:** T\n",
        "  **Description:** First line\n",
        "  second line.\n",
        "  **Run:** started 2026-10-10 09:00\n",
        "  **Trace:** commits abc1234\n",
    );
    let mut doc = Document::parse(input)?;
    doc.append_block(
        "t",
        BlockKind::Baseline,
        "red · exit 1 · abc1234 · 2026-10-10 09:00 · `cargo test`",
    )?;
    doc.append_block("t", BlockKind::Rejected, "1 · commit abc1234 · broke lint")?;
    assert_eq!(
        doc.render(),
        concat!(
            "---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n",
            "- [ ] #task owner::agent status::in-progress priority::high type::feature slug::t\n",
            "  **Title:** T\n",
            "  **Description:** First line\n",
            "  second line.\n",
            "  **Run:** started 2026-10-10 09:00\n",
            "  **Baseline:** red · exit 1 · abc1234 · 2026-10-10 09:00 · `cargo test`\n",
            "  **Trace:** commits abc1234\n",
            "  **Rejected:** 1 · commit abc1234 · broke lint\n",
        )
    );
    Ok(())
}

#[test]
fn upsert_block_preserves_per_line_eol_on_mixed_file() -> TestResult {
    let input = concat!(
        "---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n",
        "- [ ] #task owner::agent status::in-progress priority::high type::fix slug::m\n",
        "  **Run:** started 2026-10-10 09:00\r\n",
        "  **Trace:** commits abc1234\n",
    );
    let mut doc = Document::parse(input)?;
    assert!(doc.upsert_block(
        "m",
        BlockKind::Run,
        "started 2026-10-10 09:00 · outcome passed · sha:abc1234"
    )?);
    assert_eq!(
        doc.render(),
        concat!(
            "---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n",
            "- [ ] #task owner::agent status::in-progress priority::high type::fix slug::m\n",
            "  **Run:** started 2026-10-10 09:00 · outcome passed · sha:abc1234\r\n",
            "  **Trace:** commits abc1234\n",
        )
    );
    Ok(())
}

#[test]
fn insert_task_lands_before_notes_section_verbatim() -> TestResult {
    let input = concat!(
        "---\nproject: p\nstatus: active\n---\n# P\n\n## Tasks\n\n",
        "- [ ] #task owner::me status::backlog priority::low type::chore slug::buy-milk\n",
        "  **Title:** Buy milk\n\n",
        "## Notes\n\nhello\n",
    );
    let mut doc = Document::parse(input)?;
    doc.insert_task(&NewTask {
        owner: "me".into(),
        status: "backlog".into(),
        priority: "low".into(),
        task_type: "chore".into(),
        slug: "buy-milk-2".into(),
        extra_fields: vec![],
        blocks: vec![(BlockKind::Title, "Buy milk".into())],
    })?;
    assert_eq!(
        doc.render(),
        concat!(
            "---\nproject: p\nstatus: active\n---\n# P\n\n## Tasks\n\n",
            "- [ ] #task owner::me status::backlog priority::low type::chore slug::buy-milk\n",
            "  **Title:** Buy milk\n\n",
            "- [ ] #task owner::me status::backlog priority::low type::chore slug::buy-milk-2\n",
            "  **Title:** Buy milk\n\n",
            "## Notes\n\nhello\n",
        )
    );
    Ok(())
}

#[test]
fn remove_task_drops_one_trailing_blank_line_and_returns_verbatim_block() -> TestResult {
    let input = concat!(
        "---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n",
        "- [ ] #task owner::me status::backlog priority::low type::chore slug::first\n",
        "  **Title:** First\n\n",
        "- [x] #task owner::agent status::done priority::high type::fix slug::middle\n",
        "  **Title:** Middle\n",
        "  **Trace:** commits 1234567\n\n",
        "- [ ] #task owner::me status::backlog priority::low type::chore slug::last\n",
        "  **Title:** Last\n",
    );
    let mut doc = Document::parse(input)?;
    let removed = doc.remove_task("middle")?;
    assert_eq!(
        removed,
        "- [x] #task owner::agent status::done priority::high type::fix slug::middle\n  **Title:** Middle\n  **Trace:** commits 1234567\n"
    );
    assert_eq!(
        doc.render(),
        concat!(
            "---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n",
            "- [ ] #task owner::me status::backlog priority::low type::chore slug::first\n",
            "  **Title:** First\n\n",
            "- [ ] #task owner::me status::backlog priority::low type::chore slug::last\n",
            "  **Title:** Last\n",
        )
    );
    Ok(())
}

#[test]
fn upsert_block_leaves_a_hand_edited_no_op_alone_and_clears_without_a_trailing_space() -> TestResult
{
    let task = "- [ ] #task owner::agent status::backlog priority::low type::chore slug::a\n";
    let input = format!("{HEAD}## Tasks\n\n{task}  **Title:**foo\n  **Note:** old\n");
    let mut doc = Document::parse(input.clone())?;
    assert!(!doc.upsert_block("a", BlockKind::Title, "foo")?);
    assert_eq!(doc.render(), input);

    assert!(doc.upsert_block("a", BlockKind::Note, "")?);
    assert_eq!(
        doc.render(),
        format!("{HEAD}## Tasks\n\n{task}  **Title:**foo\n  **Note:**\n")
    );
    Ok(())
}

#[test]
fn append_block_below_every_block_keeps_leading_prose_leading() -> TestResult {
    let task = concat!(
        "- [ ] #task owner::agent status::backlog priority::low type::chore slug::a\n",
        "  free prose\n  **Description:** x\n",
    );
    let mut doc = Document::parse(format!("{HEAD}## Tasks\n\n{task}"))?;
    doc.append_block("a", BlockKind::Title, "T")?;
    let doc = Document::parse(doc.render())?;
    let a = doc.require_task("a")?;
    assert_eq!(a.block(&BlockKind::Title).ok_or("no Title")?.value, "T");
    assert_eq!(a.leading_indented_lines.len(), 1);
    assert_eq!(
        a.block(&BlockKind::Description)
            .ok_or("no Description")?
            .value,
        "x"
    );
    Ok(())
}
