use crate::common::{Scratch, TestResult, note, read, task};

const ASKING: &str = "owner::agent status::backlog priority::high type::feature slug::wire-it";
const BEFORE: &str = "**Before you start:** ask up to five questions";

fn start(
    scratch: &Scratch,
    extra: &[&str],
) -> Result<crate::common::Out, Box<dyn std::error::Error>> {
    let mut args = vec![
        "start",
        "wire-it",
        "--project",
        "atlas",
        "--no-baseline",
        "test",
    ];
    args.extend_from_slice(extra);
    scratch.run(&args)
}

#[test]
fn a_task_that_asks_is_not_claimed_without_questions() -> TestResult {
    let scratch = Scratch::new("questions-none")?;
    let file = scratch.project(
        "atlas",
        &note("atlas", "", &task(ASKING, &["**Title:** Wire it", BEFORE])),
    )?;
    let before = read(&file)?;
    let out = start(&scratch, &[])?;
    assert_eq!(out.code, 3, "{}", out.stderr);
    assert!(out.stderr.contains("up to 5 questions"), "{}", out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn an_unanswered_question_is_recorded_and_blocks_with_the_count() -> TestResult {
    let scratch = Scratch::new("questions-open")?;
    let file = scratch.project(
        "atlas",
        &note("atlas", "", &task(ASKING, &["**Title:** Wire it", BEFORE])),
    )?;
    let out = start(
        &scratch,
        &[
            "--ask",
            "Who reads it?",
            "--answer",
            "on-call",
            "--ask",
            "What must not change?",
        ],
    )?;
    assert_eq!(out.code, 3, "{}", out.stderr);
    assert!(
        out.stderr.contains("1 of 2 question(s) unanswered"),
        "{}",
        out.stderr
    );
    let text = read(&file)?;
    assert!(
        text.contains("**Question:** Who reads it? · answer: on-call\n"),
        "{text}"
    );
    assert!(
        text.contains("**Question:** What must not change?\n"),
        "{text}"
    );
    assert!(
        text.contains("status::backlog") && !text.contains("**Run:**"),
        "{text}"
    );

    let out = start(
        &scratch,
        &["--ask", "What must not change?", "--answer", "the CLI"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert_eq!(text.matches("**Question:**").count(), 2, "{text}");
    assert!(
        text.contains("**Question:** What must not change? · answer: the CLI\n"),
        "{text}"
    );
    assert!(
        text.contains("status::in-progress") && text.contains("**Run:**"),
        "{text}"
    );
    Ok(())
}

#[test]
fn a_sixth_question_is_refused_and_nothing_is_written() -> TestResult {
    let scratch = Scratch::new("questions-six")?;
    let file = scratch.project(
        "atlas",
        &note("atlas", "", &task(ASKING, &["**Title:** Wire it", BEFORE])),
    )?;
    let before = read(&file)?;
    let mut extra = Vec::new();
    for question in ["a?", "b?", "c?", "d?", "e?", "f?"] {
        extra.extend(["--ask", question, "--answer", "yes"]);
    }
    let out = start(&scratch, &extra)?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn the_review_quotes_the_answers_beside_the_acceptance() -> TestResult {
    let scratch = Scratch::new("questions-review")?;
    let running = ASKING.replace("status::backlog", "status::in-progress");
    let tasks = task(
        &running,
        &[
            "**Title:** Wire it",
            "**Acceptance:** the CLI is unchanged",
            BEFORE,
            "**Question:** What must not change? · answer: the CLI",
            "**Baseline:** waived · docs only · 2026-12-09 09:00",
            "**Run:** started 2026-12-09 09:00 · outcome passed · sha:abc1234",
        ],
    );
    scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&["review", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "taste: none\nwire-it: review\nacceptance: the CLI is unchanged\n\
         asked: What must not change?\n  answered: the CLI\n"
    );
    Ok(())
}
