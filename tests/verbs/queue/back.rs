use std::fs;

use crate::common::{Scratch, TestResult, read};
use crate::queue::{board, review};

#[test]
fn back_records_the_dead_end_once_and_names_a_task_not_in_review() -> TestResult {
    let scratch = Scratch::new("queue-back")?;
    let file = board(
        &scratch,
        "",
        &review(
            "again",
            &[
                "**Run:** started 2026-12-07 10:00 · outcome failed",
                "**Trace:** commit abc1234 (PR #1)",
            ],
        ),
    )?;
    let out = scratch.run(&["queue", "--back", "atlas", "again", "deleted the test"])?;
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (0, "again: back to in-progress (deleted the test)\n"),
        "{}",
        out.stderr
    );
    let after = read(&file)?;
    assert!(after.contains("status::in-progress"));
    assert!(after.contains("outcome failed · back: deleted the test\n"));
    assert!(after.contains("  **Rejected:** 1 · commit abc1234 (PR #1) · deleted the test\n"));

    fs::write(
        &file,
        after.replace("status::in-progress", "status::review"),
    )?;
    let again = scratch.run(&["queue", "--back", "atlas", "again", "deleted the test"])?;
    assert!(
        again.stdout.ends_with(" · already in the rejected list\n"),
        "{}",
        again.stdout
    );
    assert_eq!(read(&file)?.matches("**Rejected:**").count(), 1);

    let out = scratch.run(&["queue", "--back", "atlas", "ghost", "why"])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    Ok(())
}
