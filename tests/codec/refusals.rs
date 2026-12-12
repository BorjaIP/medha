use medha::error::MedhaError;
use medha::ledger::{BlockKind, CodecError, Document, NewTask};

use super::{HEAD, TASK_A, TestResult, fixture, new_task};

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
