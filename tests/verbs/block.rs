use std::fs;
use std::path::PathBuf;

use crate::common::{Scratch, TestResult, note, read, task};

fn board_from(
    scratch: &Scratch,
    status: &str,
    blocks: &[&str],
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let fields = format!("owner::agent status::{status} priority::high type::fix slug::stuck");
    scratch.project("atlas", &note("atlas", "", &task(&fields, blocks)))
}

fn board(scratch: &Scratch, blocks: &[&str]) -> Result<PathBuf, Box<dyn std::error::Error>> {
    board_from(scratch, "backlog", blocks)
}

fn block(
    scratch: &Scratch,
    reason: &str,
) -> Result<crate::common::Out, Box<dyn std::error::Error>> {
    scratch.run(&["block", "stuck", "--project", "atlas", "--reason", reason])
}

#[test]
fn backlog_in_progress_and_review_all_can_be_blocked() -> TestResult {
    for status in ["backlog", "in-progress", "review"] {
        let scratch = Scratch::new(&format!("block-from-{status}"))?;
        let file = board_from(&scratch, status, &["**Title:** Stuck"])?;
        let out = block(&scratch, "waiting on the API")?;
        assert_eq!(out.code, 0, "{status}: {}", out.stderr);
        assert_eq!(out.stdout, "stuck: blocked\n", "{status}");
        let text = read(&file)?;
        assert!(
            text.contains("status::blocked priority::high"),
            "{status}: {text}"
        );
        assert!(
            text.contains("  **Note:** blocked: waiting on the API\n"),
            "{status}: {text}"
        );
    }
    Ok(())
}

#[test]
fn a_done_task_refuses_to_be_blocked_without_force() -> TestResult {
    let scratch = Scratch::new("block-done")?;
    let fields = "owner::me status::done priority::high type::fix slug::stuck";
    let closed = note("atlas", "", &task(fields, &["**Title:** Stuck"]))
        .replace("- [ ] #task", "- [x] #task");
    let file = scratch.project("atlas", &closed)?;
    let before = fs::read(&file)?;

    let refused = block(&scratch, "not really blocked")?;
    assert_eq!(refused.code, 4, "{}", refused.stderr);
    assert!(
        refused.stderr.contains("stuck is done"),
        "{}",
        refused.stderr
    );
    assert!(refused.stdout.is_empty(), "{}", refused.stdout);
    assert_eq!(fs::read(&file)?, before);

    let forced = scratch.run(&[
        "block",
        "stuck",
        "--project",
        "atlas",
        "--reason",
        "not really blocked",
        "--force",
    ])?;
    assert_eq!(forced.code, 0, "{}", forced.stderr);
    let text = read(&file)?;
    assert!(text.contains("status::blocked"), "{text}");
    assert!(text.starts_with("---\nproject: atlas"), "{text}");
    assert!(text.contains("- [ ] #task"), "{text}");
    assert!(
        text.contains("  **Note:** blocked: not really blocked\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn repeating_the_block_neither_fails_nor_duplicates_the_reason() -> TestResult {
    let scratch = Scratch::new("block-repeat")?;
    let file = board(&scratch, &["**Title:** Stuck"])?;

    let first = block(&scratch, "waiting on the API")?;
    assert_eq!(first.code, 0, "{}", first.stderr);
    let blocked = read(&file)?;
    assert_eq!(
        blocked.matches("blocked: waiting on the API").count(),
        1,
        "{blocked}"
    );

    let again = block(&scratch, "waiting on the API")?;
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(again.stdout, "stuck: already blocked\n");
    assert_eq!(read(&file)?, blocked);

    let other = block(&scratch, "the API answered with a 503")?;
    assert_eq!(other.code, 0, "{}", other.stderr);
    let text = read(&file)?;
    assert!(
        text.contains(
            "  **Note:** blocked: waiting on the API · blocked: the API answered with a 503\n"
        ),
        "{text}"
    );
    Ok(())
}

#[test]
fn the_reason_joins_the_note_already_there() -> TestResult {
    let scratch = Scratch::new("block-note-merge")?;
    let file = board(
        &scratch,
        &["**Title:** Stuck", "**Note:** a decision worth keeping"],
    )?;
    let out = block(&scratch, "waiting on the API")?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert_eq!(text.matches("**Note:**").count(), 1, "{text}");
    assert!(
        text.contains("  **Note:** a decision worth keeping · blocked: waiting on the API\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn a_block_without_a_reason_is_a_usage_error() -> TestResult {
    let scratch = Scratch::new("block-no-reason")?;
    let file = board(&scratch, &["**Title:** Stuck"])?;
    let before = fs::read(&file)?;
    for args in [
        vec!["block", "stuck", "--project", "atlas"],
        vec!["block", "stuck", "--project", "atlas", "--reason", "  "],
    ] {
        let out = scratch.run(&args)?;
        assert_eq!(out.code, 2, "{}: {}", args.join(" "), out.stderr);
        assert!(
            out.stderr.contains("--reason is required"),
            "{}: {}",
            args.join(" "),
            out.stderr
        );
        assert_eq!(fs::read(&file)?, before);
    }
    Ok(())
}

#[test]
fn an_unknown_slug_is_a_usage_error() -> TestResult {
    let scratch = Scratch::new("block-unknown")?;
    board(&scratch, &["**Title:** Stuck"])?;
    let out = scratch.run(&[
        "block",
        "missing",
        "--project",
        "atlas",
        "--reason",
        "waiting on the API",
    ])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr.contains("task not found: missing"),
        "{}",
        out.stderr
    );
    Ok(())
}
