use crate::common::{Scratch, TestResult, task};

use super::lint;

#[test]
fn a_trace_into_a_transcript_file_is_named() -> TestResult {
    let scratch = Scratch::new("lint-sessions")?;
    let (code, out) = lint(
        &scratch,
        &task(
            "owner::agent status::backlog priority::high type::chore slug::a",
            &["**Title:** A", "**Trace:** sessions/2026-12-07.md"],
        ),
    )?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("traces to a session transcript"), "{out}");
    Ok(())
}
#[test]
fn a_malformed_outcome_word_is_not_a_receipt() -> TestResult {
    let scratch = Scratch::new("lint-outcome-word")?;
    let tasks = concat!(
        "- [ ] #task owner::agent status::review priority::high type::chore slug::a\n",
        "  **Title:** A\n",
        "  **Trace:** commit abc1234\n",
        "  **Baseline:** waived · x · 2026-12-08 11:20\n",
        "  **Run:** outcome failed2\n\n",
        "- [ ] #task owner::agent status::backlog priority::high type::chore slug::b blocked_by::a\n",
        "  **Title:** B\n",
    );
    let (code, out) = lint(&scratch, tasks)?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("a is in review with no outcome"), "{out}");
    assert!(!out.contains("failed outcome"), "{out}");
    Ok(())
}
#[test]
fn a_worktree_line_is_not_a_warning() -> TestResult {
    let scratch = Scratch::new("lint-worktree")?;
    let tasks = task(
        "owner::me status::in-progress priority::high type::chore slug::one",
        &[
            "**Title:** One",
            "**Run:** started 2026-12-09 09:00",
            "**Worktree:** /home/u/trees/one",
        ],
    );
    let (code, out) = lint(&scratch, &tasks)?;
    assert_eq!((code, out.as_str()), (0, ""), "{out}");
    Ok(())
}
#[test]
fn a_run_nobody_closed_is_stale_at_twelve_hours() -> TestResult {
    let scratch = Scratch::new("lint-stale-run")?;
    let stale = task(
        "owner::me status::in-progress priority::high type::chore slug::old",
        &["**Title:** Old", "**Run:** started 2026-12-08 21:00"],
    );
    let (code, out) = lint(&scratch, &stale)?;
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("warning: stale since 2026-12-08 21:00 with no outcome"),
        "{out}"
    );

    for (slug, run) in [
        ("eleven", "started 2026-12-08 23:00"),
        ("ended", "started 2026-12-08 20:00 · ended 2026-12-08 21:30"),
    ] {
        let fields =
            format!("owner::me status::in-progress priority::high type::chore slug::{slug}");
        let line = format!("**Run:** {run}");
        let (code, out) = lint(&scratch, &task(&fields, &["**Title:** x", line.as_str()]))?;
        assert_eq!((code, out.as_str()), (0, ""), "{out}");
    }
    Ok(())
}
#[test]
fn two_runs_without_an_optimizing_line_warn_but_do_not_fail() -> TestResult {
    let scratch = Scratch::new("lint-optimizing")?;
    let tasks = task(
        "owner::agent status::in-progress priority::high type::fix slug::a",
        &[
            "**Title:** A",
            "**Run:** started 2026-12-09 09:00 · ended 2026-12-09 09:30",
            "**Run:** started 2026-12-09 09:40 · ended 2026-12-09 10:00",
            "**Rejected:** 1 · commit abc1234 · no",
        ],
    );
    let (code, out) = lint(&scratch, &tasks)?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("2 runs and no **Optimizing:** line"), "{out}");
    Ok(())
}
#[test]
fn a_run_ended_with_no_date_is_still_open() -> TestResult {
    let scratch = Scratch::new("lint-bare-ended")?;
    let tasks = task(
        "owner::me status::in-progress priority::high type::chore slug::old",
        &[
            "**Title:** Old",
            "**Run:** started 2026-12-08 21:00 · ended · branch main",
        ],
    );
    let (code, out) = lint(&scratch, &tasks)?;
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("warning: stale since 2026-12-08 21:00 with no outcome"),
        "{out}"
    );
    Ok(())
}

#[test]
fn the_unknown_sentinel_is_a_review_of_lint_accepts() -> TestResult {
    let scratch = Scratch::new("lint-review-of-unknown")?;
    let (code, out) = lint(
        &scratch,
        &task(
            "owner::agent status::in-progress priority::high type::chore slug::a \
             review_model::codex:gpt-5 review_of::unknown",
            &["**Title:** A", "**Run:** started 2026-12-09 09:00"],
        ),
    )?;
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("outside the harness vocabulary"), "{out}");
    Ok(())
}

#[test]
fn a_review_of_outside_the_vocabulary_is_an_error() -> TestResult {
    let scratch = Scratch::new("lint-review-of-turbo")?;
    let (code, out) = lint(
        &scratch,
        &task(
            "owner::agent status::in-progress priority::high type::chore slug::a \
             review_of::turbo",
            &["**Title:** A", "**Run:** started 2026-12-09 09:00"],
        ),
    )?;
    assert_ne!(code, 0, "{out}");
    assert!(
        out.contains("review_of::turbo is outside the harness vocabulary"),
        "{out}"
    );
    Ok(())
}
