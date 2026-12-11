//! `done`: closing a task, and what that does to a **Trace:** it already carries.

use crate::common::{Scratch, TestResult, note, read, task};

const FIELDS: &str = "owner::me status::review priority::low type::chore slug::old";

fn board(
    scratch: &Scratch,
    blocks: &[&str],
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    board_with(scratch, FIELDS, blocks)
}

fn board_with(
    scratch: &Scratch,
    fields: &str,
    blocks: &[&str],
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    scratch.project("atlas", &note("atlas", "", &task(fields, blocks)))
}

#[test]
fn a_new_trace_extends_the_one_already_there() -> TestResult {
    let scratch = Scratch::new("done-trace-merge")?;
    let file = board(
        &scratch,
        &["**Title:** Old", "**Trace:** [[notes/findings]]"],
    )?;
    let out = scratch.run(&[
        "done",
        "old",
        "--project",
        "atlas",
        "--trace",
        "ran the suite",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains("  **Trace:** [[notes/findings]] · ran the suite\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn a_trace_already_there_is_not_appended_again() -> TestResult {
    let scratch = Scratch::new("done-trace-same")?;
    let file = board(&scratch, &["**Title:** Old", "**Trace:** Ran the suite."])?;
    let out = scratch.run(&[
        "done",
        "old",
        "--project",
        "atlas",
        "--trace",
        "ran the suite",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(text.contains("  **Trace:** Ran the suite.\n"), "{text}");
    assert!(!text.contains("· ran the suite"), "{text}");
    Ok(())
}

#[test]
fn a_second_done_with_a_trace_leaves_the_file_alone() -> TestResult {
    let scratch = Scratch::new("done-trace-twice")?;
    let file = board(&scratch, &["**Title:** Old"])?;
    let args = [
        "done",
        "old",
        "--project",
        "atlas",
        "--trace",
        "[[notes/findings]] verified",
    ];
    let out = scratch.run(&args)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let closed = read(&file)?;
    assert!(
        closed.contains("  **Trace:** [[notes/findings]] verified\n"),
        "{closed}"
    );
    let again = scratch.run(&args)?;
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(again.stdout, "old: already done\n");
    assert_eq!(read(&file)?, closed);
    Ok(())
}

const IN_PROGRESS: &str = "owner::agent status::in-progress priority::low type::chore slug::old";
const DONE: &str = "owner::me status::done priority::low type::chore slug::old";

#[test]
fn release_sends_an_in_progress_task_back_to_the_backlog() -> TestResult {
    let scratch = Scratch::new("done-release")?;
    let file = board_with(
        &scratch,
        IN_PROGRESS,
        &[
            "**Title:** Old",
            "**Run:** started 2026-12-08 09:00 · sha:abc1234",
        ],
    )?;
    let out = scratch.run(&[
        "done",
        "old",
        "--project",
        "atlas",
        "--release",
        "the run died",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "old: backlog (released)\n");
    let text = read(&file)?;
    assert!(text.contains("status::backlog"), "{text}");
    assert!(
        text.contains("  **Note:** released · the run died · 2026-12-09 10:00\n"),
        "{text}"
    );
    assert!(
        text.contains("  **Run:** started 2026-12-08 09:00 · sha:abc1234\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn release_refuses_a_task_in_review_and_writes_nothing() -> TestResult {
    let scratch = Scratch::new("done-release-review")?;
    let file = board_with(&scratch, FIELDS, &["**Title:** Old"])?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "done",
        "old",
        "--project",
        "atlas",
        "--release",
        "the run died",
    ])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(out.stderr.contains("--reopen"), "{}", out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn release_refuses_a_task_already_done() -> TestResult {
    let scratch = Scratch::new("done-release-done")?;
    let file = board_with(&scratch, DONE, &["**Title:** Old"])?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "done",
        "old",
        "--project",
        "atlas",
        "--release",
        "the run died",
    ])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}
