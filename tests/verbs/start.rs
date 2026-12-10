use crate::common::{Scratch, TestResult, note, read, task};

const WIRED: &str = "owner::agent status::backlog priority::high type::feature slug::wire-it";

/// The `**Run:**` line of the only task, without its indentation.
fn run_line(text: &str) -> &str {
    text.lines()
        .find(|line| line.trim_start().starts_with("**Run:**"))
        .map(|line| line.trim_start())
        .unwrap_or_default()
}

#[test]
fn a_caller_body_keeps_the_start_time_in_front() -> TestResult {
    let scratch = Scratch::new("start-run-body")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let body = "agent lilith · text";
    let out = scratch.run(&["start", "wire-it", "--project", "atlas", "--run", body])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    let line = run_line(&text);
    assert!(line.starts_with("**Run:** started "), "{line}");
    assert!(line.contains(" · agent lilith · text"), "{line}");
    assert!(line.contains(" · harness:"), "{line}");
    Ok(())
}

#[test]
fn without_a_body_the_start_time_stands_alone() -> TestResult {
    let scratch = Scratch::new("start-no-body")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&["start", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    let line = run_line(&text);
    assert!(line.starts_with("**Run:** started "), "{line}");
    assert!(line.starts_with("**Run:** started 2026-12-09 10:00 · harness:"), "{line}");
    let harness = line.rsplit("harness:").next().unwrap_or_default();
    assert!(medha::harness::known(harness), "{line}");
    Ok(())
}
