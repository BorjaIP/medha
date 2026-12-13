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
        text.contains("  **Note:** Released: the run died\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "  **Run:** started 2026-12-08 09:00 · ended 2026-12-09 10:00 · sha:abc1234 · released\n"
        ),
        "{text}"
    );
    let log = read(&scratch.project_dir("atlas").join("logs/2026-12.md"))?;
    assert!(
        log.contains("- 2026-12-09 10:00 · released · old · the run died\n"),
        "{log}"
    );
    Ok(())
}

#[test]
fn release_closes_the_last_run_and_leaves_the_earlier_one() -> TestResult {
    let scratch = Scratch::new("done-release-last-run")?;
    let file = board_with(
        &scratch,
        IN_PROGRESS,
        &[
            "**Title:** Old",
            "**Run:** started 2026-12-07 09:00 · ended 2026-12-07 10:00 · outcome failed",
            "**Run:** started 2026-12-08 09:00",
        ],
    )?;
    let out = scratch.run(&["done", "old", "--project", "atlas", "--release", "died"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains(
            "  **Run:** started 2026-12-07 09:00 · ended 2026-12-07 10:00 · outcome failed\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("  **Run:** started 2026-12-08 09:00 · ended 2026-12-09 10:00 · released\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn release_refuses_every_flag_it_cannot_carry() -> TestResult {
    let scratch = Scratch::new("done-release-flags")?;
    let file = board_with(&scratch, IN_PROGRESS, &["**Title:** Old"])?;
    let before = read(&file)?;
    let cases: &[(&str, &[&str])] = &[
        ("--trace", &["--trace", "#147"]),
        ("--run", &["--run", "started 2026-12-08 09:00"]),
        ("--note", &["--note", "a note"]),
        ("--lesson", &["--lesson", "a lesson"]),
        ("--force", &["--force"]),
        ("--reopen", &["--reopen", "why"]),
    ];
    for (flag, extra) in cases {
        let mut args = vec![
            "done",
            "old",
            "--project",
            "atlas",
            "--release",
            "the run died",
        ];
        args.extend_from_slice(extra);
        let out = scratch.run(&args)?;
        assert_eq!(out.code, 2, "{flag}: {}", out.stderr);
        assert!(out.stderr.contains(flag), "{flag}: {}", out.stderr);
        assert_eq!(read(&file)?, before, "{flag} wrote something");
    }
    Ok(())
}

#[test]
fn release_checks_the_flag_combination_before_the_blank_reason() -> TestResult {
    let scratch = Scratch::new("done-release-order")?;
    let file = board_with(&scratch, IN_PROGRESS, &["**Title:** Old"])?;
    let before = read(&file)?;
    let out = scratch.run(&["done", "old", "--project", "atlas", "--release", " "])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr.contains("--release needs a reason"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&file)?, before);

    let out = scratch.run(&[
        "done",
        "old",
        "--project",
        "atlas",
        "--reopen",
        " ",
        "--release",
        "the run died",
    ])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("--reopen cannot be combined with --release"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&file)?, before);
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

#[test]
fn closing_a_task_ends_its_open_run() -> TestResult {
    let scratch = Scratch::new("done-ends-run")?;
    let file = board(
        &scratch,
        &[
            "**Title:** Old",
            "**Run:** started 2026-12-08 09:00 \u{b7} outcome passed",
        ],
    )?;
    let out = scratch.run(&["done", "old", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains(
            "  **Run:** started 2026-12-08 09:00 \u{b7} ended 2026-12-09 10:00 \u{b7} outcome passed\n"
        ),
        "{text}"
    );
    Ok(())
}
