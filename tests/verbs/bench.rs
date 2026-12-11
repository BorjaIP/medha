use crate::common::{Scratch, TestResult, note, read, task};

const SRC: &str = "owner::agent status::done priority::high type::feature slug::src-task";
const SOURCE_RUN: &str = "**Run:** started 2026-12-09 09:00 · ended 2026-12-09 11:00 · repo /r · branch main · base 76c7d63 · outcome passed · sha:abc1234 · diff:+10/-2,3f · confidence 80";

fn source(blocks: &[&str]) -> String {
    task(SRC, blocks)
}

fn clone_args() -> Vec<&'static str> {
    vec![
        "bench",
        "clone",
        "src-task",
        "--project",
        "atlas",
        "--configs",
        "hermes:deepseek",
        "--runs",
        "1",
        "--tag",
        "t",
    ]
}

fn refuses(name: &str, blocks: &[&str]) -> TestResult {
    let scratch = Scratch::new(name)?;
    let file = scratch.project("atlas", &note("atlas", "", &source(blocks)))?;
    let before = read(&file)?;
    let out = scratch.run(&clone_args())?;
    assert_eq!(out.code, 4, "{}{}", out.stdout, out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn clone_copies_a_done_task_into_tagged_trials() -> TestResult {
    let scratch = Scratch::new("bench-clone")?;
    let blocks = source(&[
        "**Title:** Add the widget",
        "**Description:** Widgets need a flag.",
        "**Acceptance:** the flag works",
        SOURCE_RUN,
    ]);
    let file = scratch.project("atlas", &note("atlas", "", &blocks))?;
    let out = scratch.run(&[
        "bench",
        "clone",
        "src-task",
        "--project",
        "atlas",
        "--configs",
        "claude-code:sonnet,hermes:deepseek",
        "--runs",
        "2",
        "--tag",
        "wave1",
    ])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    let text = read(&file)?;
    for slug in [
        "src-task-claude-code-sonnet-1",
        "src-task-claude-code-sonnet-2",
        "src-task-hermes-deepseek-1",
        "src-task-hermes-deepseek-2",
    ] {
        assert!(text.contains(&format!("slug::{slug}")), "{slug}\n{text}");
        assert!(out.stdout.contains(slug), "{}", out.stdout);
    }
    assert!(text.contains("bench::wave1"), "{text}");
    assert!(text.contains("variant::claude-code:sonnet"), "{text}");
    assert!(text.contains("base::76c7d63"), "{text}");
    assert!(text.contains("**Title:** Add the widget"), "{text}");
    assert!(
        text.contains("**Description:** Widgets need a flag."),
        "{text}"
    );
    assert!(text.contains("**Acceptance:** the flag works"), "{text}");
    assert_eq!(text.matches("status::backlog").count(), 4, "{text}");
    Ok(())
}

#[test]
fn clone_refuses_a_source_that_is_not_done() -> TestResult {
    let not_done = "owner::agent status::backlog priority::high type::feature slug::src-task";
    let scratch = Scratch::new("bench-not-done")?;
    let file = scratch.project(
        "atlas",
        &note(
            "atlas",
            "",
            &task(not_done, &["**Title:** x", "**Acceptance:** y", SOURCE_RUN]),
        ),
    )?;
    let before = read(&file)?;
    let out = scratch.run(&clone_args())?;
    assert_eq!(out.code, 4, "{}{}", out.stdout, out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn clone_refuses_a_source_without_acceptance() -> TestResult {
    refuses("bench-no-acceptance", &["**Title:** x", SOURCE_RUN])
}

#[test]
fn clone_refuses_a_source_without_a_receipt() -> TestResult {
    refuses(
        "bench-no-receipt",
        &[
            "**Title:** x",
            "**Acceptance:** y",
            "**Run:** started 2026-12-09 09:00 · base 76c7d63",
        ],
    )
}

#[test]
fn clone_refuses_a_source_without_a_base() -> TestResult {
    refuses(
        "bench-no-base",
        &[
            "**Title:** x",
            "**Acceptance:** y",
            "**Run:** started 2026-12-09 09:00 · outcome passed · sha:abc1234",
        ],
    )
}

#[test]
fn lint_accepts_the_harness_spec_and_the_detected_form() -> TestResult {
    let scratch = Scratch::new("bench-lint-ok")?;
    let one = task(
        "owner::agent status::in-progress priority::high type::feature slug::one",
        &[
            "**Title:** one",
            "**Run:** started 2026-12-09 09:00 · harness claude-code:deepseek-v4.1-flash",
        ],
    );
    let two = task(
        "owner::agent status::in-progress priority::high type::feature slug::two",
        &[
            "**Title:** two",
            "**Run:** started 2026-12-09 09:00 · harness:codex",
        ],
    );
    scratch.project("atlas", &note("atlas", "", &(one + &two)))?;
    let out = scratch.run(&["lint", "--all"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    Ok(())
}

#[test]
fn lint_rejects_an_unknown_harness_type() -> TestResult {
    let scratch = Scratch::new("bench-lint-bad")?;
    let blocks = task(
        "owner::agent status::in-progress priority::high type::feature slug::one",
        &[
            "**Title:** one",
            "**Run:** started 2026-12-09 09:00 · harness bogus:model",
        ],
    );
    scratch.project("atlas", &note("atlas", "", &blocks))?;
    let out = scratch.run(&["lint", "--all"])?;
    assert_ne!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("unknown harness"), "{}", out.stdout);
    Ok(())
}

fn trial(slug: &str, variant: &str, run: &str, trace: &str) -> String {
    let mut out = format!(
        "- [ ] #task owner::agent status::done priority::high type::chore slug::{slug} bench::w variant::{variant}\n"
    );
    out.push_str(&format!("  **Title:** {slug}\n"));
    out.push_str(&format!("  **Run:** {run}\n"));
    if !trace.is_empty() {
        out.push_str(&format!("  **Trace:** {trace}\n"));
    }
    out.push('\n');
    out
}

#[test]
fn report_groups_variants_and_counts_spread_and_skips() -> TestResult {
    let scratch = Scratch::new("bench-report")?;
    let mut tasks = String::new();
    tasks.push_str(&trial(
        "t-a-1",
        "claude-code:sonnet",
        "started 2026-12-09 09:00 · ended 2026-12-09 11:00 · harness claude-code:sonnet · outcome passed · sha:a · diff:+10/-2,3f · confidence 80",
        "PR #1",
    ));
    tasks.push_str(&trial(
        "t-a-2",
        "claude-code:sonnet",
        "started 2026-12-09 10:00 · ended 2026-12-09 14:00 · harness claude-code:sonnet · outcome passed · sha:b · diff:+5/-1,2f · confidence 60",
        "PR #2 · PR #3",
    ));
    tasks.push_str(&trial(
        "t-b-1",
        "hermes:deepseek",
        "started 2026-12-09 09:00 · ended 2026-12-09 10:00 · harness hermes:deepseek · outcome failed · sha:c · diff:+3/-0,1f · confidence 40",
        "PR #4",
    ));
    tasks.push_str(&trial(
        "t-b-2",
        "hermes:deepseek",
        "started 2026-12-09 09:00 · harness hermes:deepseek",
        "",
    ));
    tasks.push_str(&trial(
        "t-x-1",
        "orphan",
        "started 2026-12-09 10:00 · ended 2026-12-09 10:30 · outcome passed · sha:d · diff:+1/-0,1f · confidence 50",
        "PR #5",
    ));
    scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&["bench", "report", "--tag", "w"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    let text = &out.stdout;
    assert!(
        text.starts_with(
            "variant | n | median hours | % passed | median confidence | median diff | rework\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("claude-code:sonnet | 2 | 3.0 | 100% | 70 | 9 | 1"),
        "{text}"
    );
    assert!(
        text.contains("hermes:deepseek | 1 | 1.0 | 0% | 40 | 3 | 0"),
        "{text}"
    );
    assert!(
        text.contains("unknown | 1 | 0.5 | 100% | 50 | 1 | 0"),
        "{text}"
    );
    assert!(
        text.contains("spread claude-code:sonnet: 2.0h-4.0h"),
        "{text}"
    );
    assert!(
        text.contains("1 task(s) skipped for having no receipt"),
        "{text}"
    );
    Ok(())
}

#[test]
fn clone_refuses_a_config_with_whitespace() -> TestResult {
    let scratch = Scratch::new("bench-config-space")?;
    let blocks = source(&["**Title:** x", "**Acceptance:** y", SOURCE_RUN]);
    let file = scratch.project("atlas", &note("atlas", "", &blocks))?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "bench",
        "clone",
        "src-task",
        "--project",
        "atlas",
        "--configs",
        "claude code",
        "--runs",
        "1",
        "--tag",
        "t",
    ])?;
    assert_eq!(out.code, 2, "{}{}", out.stdout, out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn clone_refuses_two_configs_that_kebab_the_same() -> TestResult {
    let scratch = Scratch::new("bench-config-dupe")?;
    let blocks = source(&["**Title:** x", "**Acceptance:** y", SOURCE_RUN]);
    let file = scratch.project("atlas", &note("atlas", "", &blocks))?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "bench",
        "clone",
        "src-task",
        "--project",
        "atlas",
        "--configs",
        "hermes:deepseek,hermes-deepseek",
        "--runs",
        "1",
        "--tag",
        "t",
    ])?;
    assert_eq!(out.code, 2, "{}{}", out.stdout, out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}
