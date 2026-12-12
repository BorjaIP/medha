use crate::common::{Scratch, TestResult, note};

use super::trial;

#[test]
fn a_trial_groups_under_its_variant_not_the_harness_it_ran_under() -> TestResult {
    let scratch = Scratch::new("bench-report-variant")?;
    let tasks = trial(
        "t-a-1",
        "claude-code:sonnet",
        "started 2026-12-09 09:00 · ended 2026-12-09 11:00 · harness hermes:deepseek · outcome passed · diff:+10/-2,3f · confidence 80",
        "PR #1",
    );
    scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&["bench", "report", "--tag", "w"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("claude-code:sonnet | 1 | 2.0 | 100% | 80 | 12 | 0"),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("hermes:deepseek |"), "{}", out.stdout);
    Ok(())
}

#[test]
fn a_report_scoped_to_a_project_reads_only_that_project() -> TestResult {
    let scratch = Scratch::new("bench-report-project")?;
    let atlas = trial(
        "t-a-1",
        "claude-code:sonnet",
        "started 2026-12-09 09:00 · ended 2026-12-09 11:00 · outcome passed · diff:+10/-2,3f · confidence 80",
        "PR #1",
    );
    let boreas = trial(
        "t-b-1",
        "hermes:deepseek",
        "started 2026-12-09 09:00 · ended 2026-12-09 11:00 · outcome passed · diff:+10/-2,3f · confidence 80",
        "PR #2",
    );
    scratch.project("atlas", &note("atlas", "", &atlas))?;
    scratch.project("boreas", &note("boreas", "", &boreas))?;
    let scoped = scratch.run(&["bench", "report", "--tag", "w", "--project", "atlas"])?;
    assert_eq!(scoped.code, 0, "{}{}", scoped.stdout, scoped.stderr);
    assert!(
        scoped.stdout.contains("claude-code:sonnet | 1 |"),
        "{}",
        scoped.stdout
    );
    assert!(
        !scoped.stdout.contains("hermes:deepseek"),
        "{}",
        scoped.stdout
    );
    let all = scratch.run(&["bench", "report", "--tag", "w"])?;
    assert!(
        all.stdout.contains("hermes:deepseek | 1 |"),
        "{}",
        all.stdout
    );
    Ok(())
}
