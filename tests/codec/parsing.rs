use medha::ledger::{BlockKind, CodecError, Document};

use super::{HEAD, TASK_A, TestResult, fixture};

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
