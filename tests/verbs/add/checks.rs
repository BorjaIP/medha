use crate::common::{Scratch, TestResult, read};

use super::board;

#[test]
fn a_new_task_carries_its_check_lines_after_acceptance() -> TestResult {
    let scratch = Scratch::new("add-check")?;
    let file = board(&scratch)?;
    let out = scratch.run(&[
        "add",
        "Add the check",
        "--project",
        "atlas",
        "--acceptance",
        "1. `cargo fmt` exits 0.",
        "--check",
        "kind: command · id: fmt · run: cargo fmt",
        "--check",
        "id: guide · kind: file-exists · path: docs/a.md",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains(
            "  **Acceptance:** 1. `cargo fmt` exits 0.\n  **Check:** id: fmt · kind: command · run: cargo fmt\n  **Check:** id: guide · kind: file-exists · path: docs/a.md\n"
        ),
        "{text}"
    );
    Ok(())
}

#[test]
fn a_check_on_a_task_already_on_the_board_is_refused() -> TestResult {
    let scratch = Scratch::new("add-check-existing")?;
    let file = board(&scratch)?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "add",
        "Old",
        "--project",
        "atlas",
        "--if-absent",
        "--owner",
        "me",
        "--priority",
        "low",
        "--check",
        "id: fmt · kind: command · run: cargo fmt",
    ])?;
    assert_eq!(out.code, 3, "{}", out.stderr);
    let last = out.stderr.lines().last().unwrap_or_default();
    assert!(
        last.ends_with("medha acceptance atlas old --check \"<line>\""),
        "{:?}",
        out.stderr
    );
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn a_malformed_check_creates_nothing() -> TestResult {
    let scratch = Scratch::new("add-check-bad")?;
    let file = board(&scratch)?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "add",
        "Nope",
        "--project",
        "atlas",
        "--check",
        "id: a · kind: manual · evidence: the log",
    ])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr.contains("unknown key `evidence`"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&file)?, before);
    Ok(())
}
