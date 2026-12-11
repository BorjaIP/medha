//! `medha lint`'s dependency pass, seen from the command line.

use super::lint;
use crate::common::{Scratch, TestResult, task};

#[test]
fn a_dependency_cycle_names_both_tasks() -> TestResult {
    let scratch = Scratch::new("lint-cycle")?;
    let tasks = [
        task(
            "owner::me status::backlog priority::low type::chore slug::a blocked_by::b",
            &[],
        ),
        task(
            "owner::me status::backlog priority::low type::chore slug::b blocked_by::a",
            &[],
        ),
    ]
    .concat();
    let (code, out) = lint(&scratch, &tasks)?;
    assert_eq!(code, 1);
    assert!(
        out.contains("dependency cycle includes a") && out.contains("dependency cycle includes b"),
        "{out}"
    );
    Ok(())
}

#[test]
fn a_review_with_a_failed_last_run_fails_unless_a_retry_passed() -> TestResult {
    let scratch = Scratch::new("lint-outcome")?;
    let review = |runs: &[&str]| {
        let mut blocks = vec![
            "**Title:** x",
            "**Trace:** commit abc1234",
            "**Baseline:** waived · x · 2026-12-08 11:20",
        ];
        blocks.extend(runs);
        task(
            "owner::agent status::review priority::low type::fix slug::a",
            &blocks,
        )
    };
    let (code, out) = lint(&scratch, &review(&["**Run:** started x · outcome failed"]))?;
    assert!(
        code == 1 && out.contains("is in review with a failed outcome"),
        "{out}"
    );
    let retried = review(&[
        "**Run:** started x · outcome failed",
        "**Run:** started y · outcome passed",
    ]);
    let (code, out) = lint(&scratch, &retried)?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("2 runs and no **Rejected:** line"), "{out}");
    Ok(())
}
