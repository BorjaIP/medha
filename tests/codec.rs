//! The ledger codec: lossless round trips, minimal byte splices and the
//! exit-code mapping of every refusal.

use std::error::Error;
use std::path::PathBuf;

use medha::error::MedhaError;
use medha::ledger::{BlockKind, CheckboxState, CodecError, Document, DocumentKind, Eol, NewTask};

type TestResult = Result<(), Box<dyn Error>>;

fn fixture(rel: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), rel].iter().collect();
    Ok(std::fs::read(path)?)
}

fn crlf(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + raw.len() / 16);
    for &b in raw {
        if b == b'\n' {
            out.push(b'\r');
        }
        out.push(b);
    }
    out
}

#[test]
fn roundtrip_all_existing_fixtures_lf_and_crlf() -> TestResult {
    let fixtures = [
        "tests/fixtures/valid.md",
        "tests/fixtures/valid-run.md",
        "tests/fixtures/valid-angle.md",
        "tests/fixtures/warn-long-description.md",
        "tests/fixtures/no-notes/project.md",
        "tests/fixtures/with-notes/project.md",
        "tests/fixtures/plugin/project.md",
        "tests/fixtures/old-project.expected.md",
        "tests/fixtures/invalid-angle.md",
        "tests/fixtures/invalid-bad-slug.md",
        "tests/fixtures/invalid-bad-value.md",
        "tests/fixtures/invalid-checkbox.md",
        "tests/fixtures/invalid-duplicate-slug.md",
        "tests/fixtures/invalid-missing-field.md",
        "tests/fixtures/invalid-no-frontmatter.md",
        "tests/fixtures/invalid-no-run.md",
        "tests/fixtures/invalid-no-trace.md",
        "tests/fixtures/invalid-old-state.md",
        "examples/demo/medha/atlas-api/project.md",
        "examples/demo/medha/atlas-api/logs/2026-11.md",
    ];
    for rel in fixtures {
        let raw = fixture(rel)?;
        let doc = Document::from_bytes(&raw)?;
        assert_eq!(doc.render_bytes(), raw.as_slice(), "LF round trip: {rel}");

        let converted = crlf(&raw);
        let doc = Document::from_bytes(&converted)?;
        assert_eq!(
            doc.render_bytes(),
            converted.as_slice(),
            "CRLF round trip: {rel}"
        );
        assert_eq!(doc.line_index().dominant_eol, Eol::Crlf, "{rel}");
    }
    Ok(())
}

#[test]
fn byte_stability_fixtures_roundtrip_and_metadata() -> TestResult {
    let dir = "tests/fixtures/byte-stability";
    for name in [
        "crlf-project.md",
        "bom-project.md",
        "mixed-project.md",
        "README.md",
    ] {
        let raw = fixture(&format!("{dir}/{name}"))?;
        let doc = Document::from_bytes(&raw)?;
        assert_eq!(doc.render_bytes(), raw.as_slice(), "{name}");
        println!("byte-identical round trip: {name} ({} bytes)", raw.len());
    }

    let raw = fixture(&format!("{dir}/crlf-project.md"))?;
    let mut doc = Document::from_bytes(&raw)?;
    let index = doc.line_index();
    assert_eq!(index.dominant_eol, Eol::Crlf);
    assert!(!index.mixed_eol);
    assert!(!index.has_bom);
    assert!(doc.set_status("keep-my-bytes", "in-progress")?);
    let out = doc.render_bytes();
    for (i, &b) in out.iter().enumerate() {
        if b == b'\n' {
            assert!(i > 0 && out[i - 1] == b'\r', "bare LF at byte {i}");
        }
    }
    println!("crlf-project.md: status change left no bare LF");

    let raw = fixture(&format!("{dir}/bom-project.md"))?;
    let mut doc = Document::from_bytes(&raw)?;
    assert!(doc.line_index().has_bom);
    assert!(!doc.line_index().trailing_newline);
    doc.append_block("keep-my-bytes", BlockKind::Run, "started 2026-10-10 09:00")?;
    assert!(doc.render_bytes().starts_with(b"\xEF\xBB\xBF"));
    assert!(!doc.render_bytes().ends_with(b"\n"));
    println!("bom-project.md: BOM kept and no final newline added");

    let raw = fixture(&format!("{dir}/mixed-project.md"))?;
    let doc = Document::from_bytes(&raw)?;
    assert!(doc.line_index().mixed_eol);
    println!("mixed-project.md: mixed EOLs flagged");
    Ok(())
}

#[test]
fn mutate_status_preserves_field_order_unknown_keys_custom_prose_and_crlf() -> TestResult {
    let input = concat!(
        "---\r\n",
        "title: Custom\r\n",
        "project: custom\r\n",
        "status: active\r\n",
        "custom_prop: 42\r\n",
        "---\r\n",
        "# Custom\r\n",
        "\r\n",
        "Keep this prose verbatim.\r\n",
        "\r\n",
        "## Tasks\r\n",
        "\r\n",
        "- [ ] #task slug::alpha priority::high estimate::2h status::backlog type::fix owner::agent\r\n",
        "  **Title:** Alpha\r\n",
        "\r\n",
        "- [X] #task owner::me status::done priority::low type::chore slug::beta\r\n",
        "  **Title:** Beta\r\n",
    );
    let mut doc = Document::parse(input)?;
    assert!(doc.set_status("alpha", "in-progress")?);
    assert_eq!(
        doc.render(),
        input.replace("status::backlog", "status::in-progress")
    );
    Ok(())
}

#[test]
fn uppercase_checkbox_preserved_on_done_and_cleared_on_reopen() -> TestResult {
    let input = concat!(
        "---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n",
        "- [X] #task owner::agent status::done priority::low type::chore slug::upper\n",
        "  **Title:** Upper\n",
    );
    let mut doc = Document::parse(input)?;
    assert_eq!(doc.require_task("upper")?.checkbox, CheckboxState::UpperX);
    assert!(!doc.set_status("upper", "done")?);
    assert_eq!(doc.render(), input);

    assert!(doc.set_status("upper", "in-progress")?);
    assert_eq!(
        doc.render(),
        concat!(
            "---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n",
            "- [ ] #task owner::agent status::in-progress priority::low type::chore slug::upper\n",
            "  **Title:** Upper\n",
        )
    );
    Ok(())
}

#[test]
fn bom_and_missing_trailing_newline_preserved_on_append_block() -> TestResult {
    let input = b"\xEF\xBB\xBF---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n- [ ] #task owner::agent status::in-progress priority::high type::fix slug::bom-task\n  **Title:** No EOF newline";
    let mut doc = Document::from_bytes(input)?;
    doc.append_block("bom-task", BlockKind::Run, "started 2026-10-10 09:00")?;
    let expected = b"\xEF\xBB\xBF---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n- [ ] #task owner::agent status::in-progress priority::high type::fix slug::bom-task\n  **Title:** No EOF newline\n  **Run:** started 2026-10-10 09:00";
    assert_eq!(doc.render_bytes(), expected.as_slice());
    Ok(())
}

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
fn parse_inline_keys_continuation_lines_and_fences() -> TestResult {
    let plugin = Document::from_bytes(&fixture("tests/fixtures/plugin/project.md")?)?;
    let sync = plugin.require_task("sync-engine-rewrite")?;
    let description = sync
        .block(&BlockKind::Description)
        .ok_or("no Description block")?;
    assert_eq!(
        description.value,
        "Replace the polling loop with a change log. Keep the old protocol readable for one release."
    );
    assert_eq!(description.line_range.len(), 2);

    let warn = Document::from_bytes(&fixture("tests/fixtures/warn-long-description.md")?)?;
    let split = warn.require_task("split-long")?;
    let description = split
        .block(&BlockKind::Description)
        .ok_or("no Description block")?;
    assert_eq!(description.line_range.len(), 2);
    assert!(
        description
            .value
            .starts_with("first line of a description lorem ipsum")
    );

    let angle = Document::from_bytes(&fixture("tests/fixtures/valid-angle.md")?)?;
    let safe = angle.require_task("safe-tags")?;
    assert_eq!(
        safe.line_range.end,
        angle.span_table().fenced_lines[0].start
    );
    assert_eq!(angle.span_table().fenced_lines.len(), 1);
    assert_eq!(angle.validate_project(), Ok(()));

    let inline = Document::parse(concat!(
        "---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n",
        "- [ ] #task owner::agent status::backlog priority::low type::chore slug::globs touch::src/**,tests/* budget::80k,25m,3a,120c\n",
    ))?;
    let task = inline.require_task("globs")?;
    assert_eq!(
        task.field("touch").ok_or("no touch")?.value,
        "src/**,tests/*"
    );
    assert_eq!(
        task.field("budget").ok_or("no budget")?.value,
        "80k,25m,3a,120c"
    );
    Ok(())
}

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

#[test]
fn error_duplicate_slug_maps_to_exit_4() -> TestResult {
    let doc = Document::from_bytes(&fixture("tests/fixtures/invalid-duplicate-slug.md")?)?;
    let expected = CodecError::DuplicateSlug {
        slug: "same-slug".into(),
        first_line: 13,
        second_line: 17,
    };
    let from_find = doc
        .find_task("same-slug")
        .err()
        .ok_or("find_task should refuse")?;
    let from_validate = doc
        .validate_project()
        .err()
        .ok_or("validate should refuse")?;
    for err in [from_find, from_validate] {
        assert_eq!(err, expected);
        assert_eq!(err.exit_code(), 4);
        assert_eq!(MedhaError::from(err).code(), 4);
    }
    Ok(())
}

#[test]
fn error_missing_status_maps_to_exit_4() -> TestResult {
    let input = concat!(
        "---\nproject: p\nstatus: active\n---\n\n## Tasks\n\n",
        "- [ ] #task owner::agent priority::high type::fix slug::no-status\n",
        "  **Title:** Broken\n",
    );
    let mut doc = Document::parse(input)?;
    let err = doc
        .set_status("no-status", "in-progress")
        .err()
        .ok_or("set_status should refuse")?;
    assert_eq!(
        err,
        CodecError::MissingStatus {
            slug: "no-status".into(),
            line: 8
        }
    );
    assert_eq!(err.exit_code(), 4);
    assert_eq!(MedhaError::from(err).code(), 4);
    assert_eq!(doc.render(), input);
    Ok(())
}

#[test]
fn error_unterminated_blocks_map_to_exit_4() -> TestResult {
    let frontmatter = "---\nproject: p\nstatus: active\n";
    let fence = "---\nproject: p\nstatus: active\n---\n\n```\nunclosed\n";
    let orphan = "  **Run:** started 2026-10-10 09:00\n";

    for input in [frontmatter, fence, orphan] {
        let doc = Document::parse(input)?;
        assert_eq!(doc.render(), input);
        let err = doc
            .validate_project()
            .err()
            .ok_or("validate should refuse")?;
        assert_eq!(err.exit_code(), 4);
        assert_eq!(MedhaError::from(err.clone()).code(), 4);
        match input {
            i if i == frontmatter => {
                assert_eq!(err, CodecError::UnterminatedFrontmatter { open_line: 1 });
            }
            i if i == fence => {
                assert_eq!(err, CodecError::UnterminatedFence { open_line: 6 });
            }
            _ => assert!(
                matches!(err, CodecError::UnterminatedBlock { line: 1, .. }),
                "{err:?}"
            ),
        }
    }
    Ok(())
}

#[test]
fn a_field_after_a_blank_line_stays_with_its_task() -> TestResult {
    let a = concat!(
        "- [x] #task owner::agent status::done priority::low type::chore slug::a\n",
        "  **Title:** A\n\n  loose prose\n\n  **Trace:** #147 x\n    wrapped\n",
    );
    let b = "- [ ] #task owner::agent status::backlog priority::low type::chore slug::b\n  **Title:** B\n";
    let input = format!("{HEAD}## Tasks\n\n{a}\n{b}");
    let mut doc = Document::parse(input)?;
    assert_eq!(doc.validate_project(), Ok(()));
    let task = doc.require_task("a")?;
    let values: Vec<_> = task.blocks.iter().map(|b| b.value.as_str()).collect();
    assert_eq!(values, ["A", "#147 x wrapped"]);

    assert!(doc.upsert_block("a", BlockKind::Title, "A2")?);
    assert_eq!(doc.remove_task("a")?, a.replace("** A\n", "** A2\n"));
    assert_eq!(doc.render(), format!("{HEAD}## Tasks\n\n{b}"));
    Ok(())
}

#[test]
fn a_blank_line_takes_no_prose_or_section_into_the_task() -> TestResult {
    let task = "- [ ] #task owner::agent status::backlog priority::low type::chore slug::a\n  **Title:** A\n";
    let input = format!("{HEAD}## Tasks\n\n{task}\n  loose prose\n\n## Notes\n\n  **Run:** x\n");
    let mut doc = Document::parse(input)?;
    assert!(matches!(
        doc.validate_project(),
        Err(CodecError::UnterminatedBlock { .. })
    ));
    assert_eq!(doc.require_task("a")?.blocks.len(), 1);
    assert_eq!(doc.remove_task("a")?, task);
    Ok(())
}

#[test]
fn error_invalid_utf8_nul_and_task_not_found_exit_codes() -> TestResult {
    let err = Document::from_bytes(&[0xFF, 0xFE])
        .err()
        .ok_or("invalid UTF-8 should refuse")?;
    assert!(matches!(err, CodecError::InvalidUtf8 { .. }));
    assert_eq!(err.exit_code(), 2);

    let err = Document::from_bytes(b"---\nproject: p\0\n---\n")
        .err()
        .ok_or("NUL should refuse")?;
    assert_eq!(err, CodecError::NulByte { byte_offset: 14 });
    assert_eq!(err.exit_code(), 2);

    let doc = Document::parse("---\nproject: p\nstatus: active\n---\n")?;
    let err = doc
        .require_task("ghost")
        .err()
        .ok_or("ghost should be missing")?;
    assert_eq!(
        err,
        CodecError::TaskNotFound {
            slug: "ghost".into()
        }
    );
    assert_eq!(err.exit_code(), 1);
    Ok(())
}

const HEAD: &str = "---\nproject: p\nstatus: active\n---\n\n";
const TASK_A: &str =
    "- [ ] #task owner::agent status::backlog priority::low type::chore slug::a\n  **Title:** A\n";

#[test]
fn inline_code_on_a_fence_like_line_does_not_hide_later_tasks() -> TestResult {
    let doc = Document::parse(format!(
        "{HEAD}## Notes\n\n```foo```\n\n## Tasks\n\n{TASK_A}"
    ))?;
    assert_eq!(doc.tasks().len(), 1);
    assert_eq!(doc.validate_project(), Ok(()));
    Ok(())
}

#[test]
fn one_space_indented_blocks_belong_to_their_task_and_archive_with_it() -> TestResult {
    let task_b = concat!(
        "- [ ] #task owner::agent status::done priority::low type::chore slug::b\n",
        " **Title:** B\n",
        " **Trace:** t\n",
    );
    let mut doc = Document::parse(format!("{HEAD}## Tasks\n\n{TASK_A}\n{task_b}"))?;
    let b = doc.require_task("b")?;
    assert!(b.block(&BlockKind::Title).is_some());
    assert!(b.block(&BlockKind::Trace).is_some());

    assert_eq!(doc.remove_task("b")?, task_b);
    assert_eq!(doc.render(), format!("{HEAD}## Tasks\n\n{TASK_A}\n"));
    Ok(())
}

#[test]
fn conflict_markers_in_frontmatter_are_refused_and_setext_rules_are_not() -> TestResult {
    let conflicted = concat!(
        "---\n<<<<<<< HEAD\nproject: a\n=======\nproject: b\n>>>>>>> other\n",
        "status: active\n---\n\n## Tasks\n\n",
    );
    let err = Document::parse(conflicted)?
        .validate_project()
        .err()
        .ok_or("conflict should refuse")?;
    assert_eq!(err, CodecError::ConflictMarker { line: 2 });
    assert_eq!(err.exit_code(), 4);

    let mut doc = Document::parse(format!(
        "{HEAD}## Tasks\n\n{TASK_A}\n## Notes\n\nOverview\n=======\n"
    ))?;
    assert_eq!(doc.validate_project(), Ok(()));
    assert!(doc.set_status("a", "in-progress")?);
    Ok(())
}

#[test]
fn frontmatter_quoted_values_keep_a_hash_and_tab_comments_are_cut() -> TestResult {
    let doc = Document::parse(concat!(
        "---\ntitle: \"Fix #42 bug\"\nrepo: \"/mnt/c/Work #1/repo\"\n",
        "status: active\t# note\nowner: 'bob' # me\n---\n",
    ))?;
    let front = doc.frontmatter().ok_or("no frontmatter")?;
    let value = |key: &str| front.get(key).map(|f| f.value.as_str());
    assert_eq!(value("title"), Some("Fix #42 bug"));
    assert_eq!(value("repo"), Some("/mnt/c/Work #1/repo"));
    assert_eq!(value("status"), Some("active"));
    assert_eq!(value("owner"), Some("bob"));
    Ok(())
}

fn new_task() -> NewTask {
    NewTask {
        owner: "agent".into(),
        status: "backlog".into(),
        priority: "low".into(),
        task_type: "chore".into(),
        slug: "b".into(),
        extra_fields: vec![],
        blocks: vec![],
    }
}

#[test]
fn empty_inline_values_are_not_fields_and_are_not_written() -> TestResult {
    let doc = Document::parse(format!(
        "{HEAD}## Tasks\n\n- [ ] #task owner::agent status:: slug::a\n"
    ))?;
    assert_eq!(doc.require_task("a")?.status(), None);
    assert!(matches!(
        doc.validate_project(),
        Err(CodecError::MissingStatus { .. })
    ));

    let input = format!("{HEAD}## Tasks\n\n{TASK_A}");
    let mut doc = Document::parse(input.clone())?;
    let err = doc
        .insert_task(&NewTask {
            owner: String::new(),
            ..new_task()
        })
        .err()
        .ok_or("empty owner should refuse")?;
    assert!(matches!(err, CodecError::InvalidFieldValue { .. }));
    assert_eq!(doc.render(), input);
    Ok(())
}

#[test]
fn insert_task_and_block_writers_refuse_invalid_statuses_keys_and_kind_names() -> TestResult {
    let input = format!("{HEAD}## Tasks\n\n{TASK_A}");
    let pairs = |v: &[(&str, &str)]| -> Vec<(String, String)> {
        v.iter().map(|(k, x)| ((*k).into(), (*x).into())).collect()
    };
    let bad_tasks = [
        NewTask {
            status: "bogus".into(),
            ..new_task()
        },
        NewTask {
            extra_fields: pairs(&[("slug", "x")]),
            ..new_task()
        },
        NewTask {
            extra_fields: pairs(&[("touch", "a"), ("touch", "b")]),
            ..new_task()
        },
        NewTask {
            blocks: vec![(BlockKind::Unknown("a:b".into()), "v".into())],
            ..new_task()
        },
    ];
    for bad in &bad_tasks {
        let mut doc = Document::parse(input.clone())?;
        assert!(doc.insert_task(bad).is_err(), "{bad:?}");
        assert_eq!(doc.render(), input);
    }

    for name in ["", "a:b", "a*b", "a\nb", "a\rb", "a\0b"] {
        let mut doc = Document::parse(input.clone())?;
        assert!(
            doc.append_block("a", BlockKind::Unknown(name.into()), "v")
                .is_err(),
            "{name:?}"
        );
        assert!(
            doc.upsert_block("a", BlockKind::Unknown(name.into()), "v")
                .is_err(),
            "{name:?}"
        );
        assert_eq!(doc.render(), input);
    }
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
