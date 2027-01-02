use std::fs;
use std::path::Path;
use std::process::Command;

use crate::common::{Scratch, TestResult, collect, note, read, task};

mod checks;

const WIRED: &str = "owner::agent status::backlog priority::high type::feature slug::wire-it";

fn repository(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(dir)?;
    for args in [
        &["init", "-q"][..],
        &["commit", "-qm", "base", "--allow-empty"][..],
    ] {
        let out = collect(
            Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(dir)
                .env("GIT_CONFIG_GLOBAL", "/dev/null"),
        )?;
        assert_eq!(out.code, 0, "git {args:?}: {}", out.stderr);
    }
    Ok(())
}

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
    let body = "repo /r · branch main · agent lilith · text";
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
fn a_body_that_names_no_repo_and_no_branch_is_refused() -> TestResult {
    let scratch = Scratch::new("start-run-body-error")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let before = read(&file)?;
    let body = "error: the following required arguments were not provided";
    let out = scratch.run(&["start", "wire-it", "--project", "atlas", "--run", body])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr.contains("names no repo and no branch"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&file)?, before);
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
    assert!(
        lines[run].starts_with("**Run:** started 2026-12-09 10:00 · harness:"),
        "{}",
        lines[run]
    );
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

#[test]
fn a_run_in_the_projects_repo_records_that_checkout() -> TestResult {
    let scratch = Scratch::new("start-checkout-own")?;
    let repo = scratch.root.join("repo");
    repository(&repo)?;
    let repo = fs::canonicalize(&repo)?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project(
        "atlas",
        &note("atlas", &format!("repo: {}\n", repo.display()), &tasks),
    )?;
    let mut cmd = scratch.cmd(&["start", "wire-it", "--project", "atlas"]);
    cmd.current_dir(&repo);
    let out = collect(&mut cmd)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    let line = run_line(&text);
    assert!(
        line.ends_with(&format!(" · checkout:{}", repo.display())),
        "{line}"
    );
    Ok(())
}

#[test]
fn a_run_in_another_repository_records_no_checkout() -> TestResult {
    let scratch = Scratch::new("start-checkout-foreign")?;
    let repo = scratch.root.join("repo");
    repository(&repo)?;
    let elsewhere = scratch.root.join("elsewhere");
    repository(&elsewhere)?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project(
        "atlas",
        &note("atlas", &format!("repo: {}\n", repo.display()), &tasks),
    )?;
    let mut cmd = scratch.cmd(&["start", "wire-it", "--project", "atlas"]);
    cmd.current_dir(&elsewhere);
    let out = collect(&mut cmd)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    let line = run_line(&text);
    assert!(!line.contains("checkout:"), "{line}");
    Ok(())
}

#[test]
fn a_harness_flag_writes_the_spec_verbatim() -> TestResult {
    let scratch = Scratch::new("start-harness")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&[
        "start",
        "wire-it",
        "--project",
        "atlas",
        "--harness",
        "claude-code:deepseek-v4.1-flash",
    ])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    let line = run_line(&read(&file)?).to_owned();
    assert!(
        line.contains(" · harness claude-code:deepseek-v4.1-flash"),
        "{line}"
    );
    assert!(!line.contains(" · harness:"), "{line}");
    Ok(())
}

#[test]
fn an_unknown_harness_type_is_refused_and_writes_nothing() -> TestResult {
    let scratch = Scratch::new("start-harness-bad")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "start",
        "wire-it",
        "--project",
        "atlas",
        "--harness",
        "grok:fast",
    ])?;
    assert_eq!(out.code, 2, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("--harness takes"), "{}", out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}
