use std::fs;

use serde_json::Value;

use crate::common::{Scratch, TestResult, anti_vision, note, read, task};

const FIELDS: &str = "owner::me status::backlog priority::low type::chore slug::old";

fn board(
    scratch: &Scratch,
    blocks: &[&str],
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    anti_vision(&scratch.project_dir("atlas"))?;
    scratch.project("atlas", &note("atlas", "", &task(FIELDS, blocks)))
}

#[test]
fn creates_a_note_and_links_it_from_the_task() -> TestResult {
    let scratch = Scratch::new("note-create")?;
    let file = board(&scratch, &["**Title:** Old"])?;
    let out = scratch.run(&[
        "note",
        "lock-namespacing",
        "--project",
        "atlas",
        "--body",
        "We chose X because <reason>.\n```\n<raw>\n```",
        "--link-task",
        "old",
    ])?;
    let path = scratch
        .project_dir("atlas")
        .join("notes/lock-namespacing.md");
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (0, format!("{}\n", path.display()).as_str()),
        "{}",
        out.stderr
    );
    assert_eq!(
        read(&path)?,
        "# Lock namespacing\n\nWe chose X because `<reason>`.\n```\n<raw>\n```\n"
    );
    assert!(read(&file)?.contains("  **Trace:** [[notes/lock-namespacing]]\n"));
    let lint = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(
        (lint.code, lint.stdout.as_str()),
        (0, ""),
        "{}",
        lint.stderr
    );
    Ok(())
}

#[test]
fn a_second_link_extends_the_trace_once() -> TestResult {
    let scratch = Scratch::new("note-trace")?;
    let file = board(&scratch, &["**Title:** Old", "**Trace:** branch x"])?;
    for _ in 0..2 {
        let out = scratch.run(&[
            "note",
            "why",
            "--project",
            "atlas",
            "--link-task",
            "old",
            "--append",
            "--body",
            "more",
        ])?;
        assert_eq!(out.code, 0, "{}", out.stderr);
    }
    assert!(read(&file)?.contains("**Trace:** branch x · [[notes/why]]\n"));
    Ok(())
}

#[test]
fn append_adds_a_dated_section_and_keeps_crlf() -> TestResult {
    let scratch = Scratch::new("note-append")?;
    board(&scratch, &["**Title:** Old"])?;
    let path = scratch.project_dir("atlas").join("notes/why.md");
    anti_vision(&scratch.project_dir("atlas"))?;
    fs::write(&path, "# Why\r\n\r\nfirst")?;

    let refused = scratch.run(&["note", "why", "--project", "atlas", "--body", "x"])?;
    assert_eq!(refused.code, 4, "{}", refused.stderr);
    assert!(refused.stderr.contains("pass --append"));

    let out = scratch.run(&[
        "note",
        "why",
        "--project",
        "atlas",
        "--append",
        "--heading",
        "Later",
        "--body",
        "second",
        "--json",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(json["action"], "appended");
    assert_eq!(
        read(&path)?,
        "# Why\r\n\r\nfirst\r\n\r\n## Later (2026-12-09)\r\n\r\nsecond\r\n"
    );

    let empty = scratch.run(&["note", "why", "--project", "atlas", "--append"])?;
    assert_eq!(empty.code, 2, "{}", empty.stderr);
    Ok(())
}

#[test]
fn a_missing_task_writes_nothing() -> TestResult {
    let scratch = Scratch::new("note-missing")?;
    let file = board(&scratch, &["**Title:** Old"])?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "note",
        "why",
        "--project",
        "atlas",
        "--body",
        "x",
        "--link-task",
        "ghost",
    ])?;
    assert_eq!(out.code, 3, "{}", out.stderr);
    assert!(!scratch.project_dir("atlas").join("notes/why.md").exists());
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn bad_topics_and_conflicting_bodies_are_usage_errors() -> TestResult {
    let scratch = Scratch::new("note-usage")?;
    board(&scratch, &["**Title:** Old"])?;
    for topic in ["../x", "Has Space", "UPPER"] {
        let out = scratch.run(&["note", topic, "--project", "atlas"])?;
        assert_eq!(out.code, 2, "{topic}: {}", out.stderr);
    }
    let both = scratch.run(&["note", "x", "--project", "atlas", "--body", "a", "--stdin"])?;
    assert_eq!(both.code, 2, "{}", both.stderr);
    Ok(())
}

#[test]
fn credentials_are_refused_and_tokens_redacted() -> TestResult {
    let scratch = Scratch::new("note-secrets")?;
    board(&scratch, &["**Title:** Old"])?;
    let refused = scratch.run(&[
        "note",
        "keys",
        "--project",
        "atlas",
        "--body",
        "copy .env here",
    ])?;
    assert_eq!(refused.code, 4, "{}", refused.stderr);
    assert!(!scratch.project_dir("atlas").join("notes/keys.md").exists());

    let token = "Zk3JqP9xLm2Vb7TnWc4RdY8sHf5GuA1e";
    let out = scratch.run(&[
        "note",
        "keys",
        "--project",
        "atlas",
        "--body",
        &format!("id {token}"),
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stderr.contains("redacted"), "{}", out.stderr);
    let text = read(&scratch.project_dir("atlas").join("notes/keys.md"))?;
    assert!(
        text.contains("[redacted]") && !text.contains(token),
        "{text}"
    );
    Ok(())
}
