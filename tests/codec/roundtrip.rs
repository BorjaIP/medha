use medha::ledger::{BlockKind, CheckboxState, Document, Eol};

use super::{TestResult, crlf, fixture};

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
