use std::fs;
use std::path::PathBuf;

use crate::common::{Out, Scratch, TestResult, note, read, task};

const RUNNING: &str = "owner::agent status::in-progress priority::high type::feature slug::wire-it";

fn board(scratch: &Scratch, tasks: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    scratch.project("atlas", &note("atlas", "", tasks))
}

fn review(scratch: &Scratch, slug: &str) -> Result<Out, Box<dyn std::error::Error>> {
    scratch.run(&["review", slug, "--project", "atlas"])
}

#[test]
fn an_in_progress_task_moves_to_review_and_nothing_else() -> TestResult {
    let scratch = Scratch::new("review-move")?;
    let file = board(
        &scratch,
        &task(
            RUNNING,
            &[
                "**Title:** Wire it",
                "**Run:** started 2026-12-09 09:00 · outcome passed · sha:abc1234",
                "**Trace:** abc1234 adds the thing",
            ],
        ),
    )?;
    let before = read(&file)?;
    let out = review(&scratch, "wire-it")?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "wire-it: review\n");
    assert_eq!(
        read(&file)?,
        before.replace("status::in-progress", "status::review")
    );
    Ok(())
}

#[test]
fn a_second_call_says_already_in_review_and_writes_nothing() -> TestResult {
    let scratch = Scratch::new("review-twice")?;
    let file = board(&scratch, &task(RUNNING, &["**Title:** Wire it"]))?;
    assert_eq!(review(&scratch, "wire-it")?.code, 0);
    let once = fs::read(&file)?;
    let again = review(&scratch, "wire-it")?;
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(again.stdout, "wire-it: already in review\n");
    assert_eq!(fs::read(&file)?, once);
    Ok(())
}

#[test]
fn a_done_task_cannot_move_back_to_review() -> TestResult {
    let scratch = Scratch::new("review-done")?;
    let file = board(
        &scratch,
        &task(
            "owner::agent status::done priority::high type::feature slug::settled",
            &["**Title:** Settled"],
        ),
    )?;
    let before = fs::read(&file)?;
    let out = review(&scratch, "settled")?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("settled cannot move to review from status done"),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn an_unknown_slug_is_a_usage_error() -> TestResult {
    let scratch = Scratch::new("review-missing")?;
    let file = board(&scratch, &task(RUNNING, &["**Title:** Wire it"]))?;
    let before = fs::read(&file)?;
    let out = review(&scratch, "never-there")?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr.contains("task not found: never-there"),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn a_trace_extends_the_one_already_there() -> TestResult {
    let scratch = Scratch::new("review-trace-merge")?;
    let file = board(
        &scratch,
        &task(
            RUNNING,
            &["**Title:** Wire it", "**Trace:** abc1234 adds the thing"],
        ),
    )?;
    let out = scratch.run(&[
        "review",
        "wire-it",
        "--project",
        "atlas",
        "--trace",
        "def5678 fixes it",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "wire-it: review\n");
    let text = read(&file)?;
    assert!(text.contains("status::review"), "{text}");
    assert!(
        text.contains("  **Trace:** abc1234 adds the thing · def5678 fixes it\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn a_trace_is_created_when_there_is_none() -> TestResult {
    let scratch = Scratch::new("review-trace-new")?;
    let file = board(&scratch, &task(RUNNING, &["**Title:** Wire it"]))?;
    let out = scratch.run(&[
        "review",
        "wire-it",
        "--project",
        "atlas",
        "--trace",
        "def5678 fixes it",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(text.contains("status::review"), "{text}");
    assert!(text.contains("  **Trace:** def5678 fixes it\n"), "{text}");
    Ok(())
}

#[test]
fn a_trace_already_there_is_not_appended_again() -> TestResult {
    let scratch = Scratch::new("review-trace-same")?;
    let file = board(
        &scratch,
        &task(
            RUNNING,
            &["**Title:** Wire it", "**Trace:** Ran the suite."],
        ),
    )?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "review",
        "wire-it",
        "--project",
        "atlas",
        "--trace",
        "ran the suite",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert_eq!(
        text,
        before.replace("status::in-progress", "status::review")
    );
    assert!(!text.contains("· ran the suite"), "{text}");
    Ok(())
}
