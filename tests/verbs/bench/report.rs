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
