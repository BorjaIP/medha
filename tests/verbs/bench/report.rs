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

fn costed(slug: &str, tag: &str, extra: &str, outcome: &str, tokens: u32) -> String {
    format!(
        "- [ ] #task owner::agent status::done priority::high type::chore slug::{slug} bench::{tag} variant::claude-code:sonnet{extra}\n  **Title:** {slug}\n  **Run:** started 2026-12-09 09:00 · ended 2026-12-09 10:00 · outcome {outcome} · confidence 80\n  **Budget:** opened 2026-12-09 09:00 · spent {tokens} tokens, 3 calls, 2 turns, peak 10, 60s\n\n"
    )
}

#[test]
fn cost_per_success_spread_and_the_held_out_split() -> TestResult {
    let scratch = Scratch::new("bench-report-eval")?;
    let mut tasks = String::new();
    tasks.push_str(&costed("a-claude-code-sonnet-1", "full", "", "passed", 100));
    tasks.push_str(&costed("a-claude-code-sonnet-2", "full", "", "failed", 300));
    tasks.push_str(&costed("b-claude-code-sonnet-1", "full", "", "passed", 200));
    tasks.push_str(&costed("b-claude-code-sonnet-2", "full", "", "passed", 200));
    tasks.push_str(&costed(
        "a-claude-code-sonnet-1",
        "nogate",
        "",
        "failed",
        50,
    ));
    tasks.push_str(&costed(
        "c-claude-code-sonnet-1",
        "full",
        " holdout::true",
        "passed",
        9,
    ));
    scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&["bench", "report", "--tag", "full"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("cost claude-code:sonnet: 266 tokens per success\n"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout
            .contains("2 case(s): 1 passed every run, 0 passed none, 1 mixed"),
        "{}",
        out.stdout
    );
    let held = scratch.run(&["bench", "report", "--holdout", "--tag", "full"])?;
    assert!(
        held.stdout.contains("claude-code:sonnet | 1 |"),
        "{}",
        held.stdout
    );
    assert!(
        held.stdout
            .contains("cost claude-code:sonnet: 9 tokens per success\n"),
        "{}",
        held.stdout
    );
    let arms = scratch.run(&["bench", "report", "--arms"])?;
    assert!(
        arms.stdout.contains("full/claude-code:sonnet | 4 |"),
        "{}",
        arms.stdout
    );
    assert!(
        arms.stdout.contains("nogate/claude-code:sonnet | 1 |"),
        "{}",
        arms.stdout
    );
    Ok(())
}
