use std::fs;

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
    assert!(
        line.starts_with("**Run:** started 2026-12-09 10:00 · harness:"),
        "{line}"
    );
    let harness = line.rsplit("harness:").next().unwrap_or_default();
    assert!(medha::harness::known(harness), "{line}");
    Ok(())
}

#[test]
fn a_worktree_is_recorded_under_the_run() -> TestResult {
    let scratch = Scratch::new("start-worktree")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&[
        "start",
        "wire-it",
        "--project",
        "atlas",
        "--worktree",
        "/home/u/trees/wire-it",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    let lines: Vec<&str> = text.lines().map(str::trim_start).collect();
    let run = lines
        .iter()
        .position(|line| line.starts_with("**Run:**"))
        .ok_or("no Run line")?;
    assert_eq!(lines[run + 1], "**Worktree:** /home/u/trees/wire-it");
    assert_eq!(lines[run], "**Run:** started 2026-12-09 10:00");
    Ok(())
}

#[test]
fn without_the_flag_no_worktree_line_is_written() -> TestResult {
    let scratch = Scratch::new("start-no-worktree")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&["start", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(!read(&file)?.contains("**Worktree:**"));
    Ok(())
}

#[test]
fn a_relative_worktree_path_is_refused() -> TestResult {
    let scratch = Scratch::new("start-worktree-relative")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "start",
        "wire-it",
        "--project",
        "atlas",
        "--worktree",
        "trees/wire-it",
    ])?;
    assert_eq!(out.code, 2, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stderr
            .contains("--worktree needs an absolute path on one line"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn a_worktree_path_with_a_newline_is_refused() -> TestResult {
    let scratch = Scratch::new("start-worktree-newline")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&[
        "start",
        "wire-it",
        "--project",
        "atlas",
        "--worktree",
        "/home/u/tree\n**Run:** started 2000-01-01 00:00",
    ])?;
    assert_eq!(out.code, 2, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stderr
            .contains("--worktree needs an absolute path on one line"),
        "{}",
        out.stderr
    );
    assert!(!read(&file)?.contains("**Worktree:**"));
    Ok(())
}

#[test]
fn an_untrusted_command_is_not_run_for_the_baseline() -> TestResult {
    let scratch = Scratch::new("start-untrusted")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let dir = scratch.project_dir("atlas");
    fs::write(
        dir.join("verify.md"),
        "written-by: agent\ncommand: echo ran > ran.txt\n",
    )?;
    let out = scratch.run(&["start", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(!dir.join("ran.txt").exists(), "the agent command ran");
    assert!(
        read(&file)?
            .contains("**Baseline:** skipped · command not written by a person · 2026-12-09 10:00"),
        "{}",
        read(&file)?
    );
    Ok(())
}
