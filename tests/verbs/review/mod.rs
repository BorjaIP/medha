use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::{Out, Scratch, TestResult, collect, note, read, task};

mod branch;
mod checkout;

const RUNNING: &str = "owner::agent status::in-progress priority::high type::feature slug::wire-it";
const BASELINE: &str = "**Baseline:** waived · docs only · 2026-12-09 09:00";
const PASSED: &str = "**Run:** started 2026-12-09 09:00 · outcome passed · sha:abc1234";
const FAILED: &str = "**Run:** started 2026-12-09 09:00 · outcome failed · sha:abc1234";

fn git(repo: &Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let out = collect(
        Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null"),
    )?;
    assert_eq!(out.code, 0, "git {args:?}: {}", out.stderr);
    Ok(out.stdout.trim().to_owned())
}

fn commit(repo: &Path, text: &str) -> Result<String, Box<dyn std::error::Error>> {
    fs::write(repo.join("a.txt"), text)?;
    git(repo, &["add", "-A"])?;
    git(repo, &["commit", "-q", "-m", text])?;
    git(repo, &["rev-parse", "--short", "HEAD"])
}

fn board(scratch: &Scratch, tasks: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    scratch.project("atlas", &note("atlas", "", tasks))
}

fn review(scratch: &Scratch, slug: &str) -> Result<Out, Box<dyn std::error::Error>> {
    scratch.run(&["review", slug, "--project", "atlas"])
}

#[test]
fn an_in_progress_task_moves_to_review_and_nothing_else() -> TestResult {
    let scratch = Scratch::new("review-move")?;
    let file = board(
        &scratch,
        &task(
            RUNNING,
            &[
                "**Title:** Wire it",
                BASELINE,
                PASSED,
                "**Trace:** abc1234 adds the thing",
            ],
        ),
    )?;
    let before = read(&file)?;
    let out = review(&scratch, "wire-it")?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "wire-it: review\n");
    assert_eq!(
        read(&file)?,
        before.replace("status::in-progress", "status::review")
    );
    Ok(())
}

#[test]
fn without_a_passing_receipt_the_move_is_refused() -> TestResult {
    for (tag, run) in [
        ("review-no-receipt", "**Run:** started 2026-12-09 09:00"),
        ("review-failed-receipt", FAILED),
    ] {
        let scratch = Scratch::new(tag)?;
        let file = board(
            &scratch,
            &task(RUNNING, &["**Title:** Wire it", BASELINE, run]),
        )?;
        let before = fs::read(&file)?;
        let out = review(&scratch, "wire-it")?;
        assert_eq!(out.code, 6, "{}", out.stderr);
        assert!(
            out.stderr.contains("refusing to review 'wire-it'"),
            "{}",
            out.stderr
        );
        assert_eq!(fs::read(&file)?, before);
    }
    Ok(())
}

#[test]
fn without_a_baseline_the_move_is_refused() -> TestResult {
    let scratch = Scratch::new("review-no-baseline")?;
    let file = board(&scratch, &task(RUNNING, &["**Title:** Wire it", PASSED]))?;
    let before = fs::read(&file)?;
    let out = review(&scratch, "wire-it")?;
    assert_eq!(out.code, 5, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("checks-fail-first: wire-it has no baseline"),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn a_pass_at_a_head_that_moved_is_stale_until_verified_again() -> TestResult {
    let scratch = Scratch::new("review-stale")?;
    let repo = scratch.root.join("work");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "trunk"])?;
    commit(&repo, "one\n")?;
    git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"])?;
    git(&repo, &["checkout", "-q", "-b", "feat"])?;
    let head = commit(&repo, "two\n")?;
    let stamped = format!("**Run:** started 2026-12-09 09:00 · outcome passed · sha:{head}");
    let tasks = [
        task(RUNNING, &["**Title:** Wire it", BASELINE, &stamped]),
        task(
            "owner::agent status::in-progress priority::high type::feature slug::unstamped",
            &[
                "**Title:** Unstamped",
                BASELINE,
                "**Run:** started 2026-12-09 09:00 · outcome passed",
            ],
        ),
    ]
    .concat();
    let file = scratch.project(
        "atlas",
        &note("atlas", &format!("repo: {}\n", repo.display()), &tasks),
    )?;
    commit(&repo, "three\n")?;
    let before = fs::read(&file)?;
    let out = review(&scratch, "wire-it")?;
    assert_eq!(out.code, 6, "{}", out.stderr);
    assert!(
        out.stderr
            .contains(&format!("the pass at {head} no longer matches the head")),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    let out = review(&scratch, "unstamped")?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    Ok(())
}

#[test]
fn a_task_that_is_not_in_progress_is_refused() -> TestResult {
    let scratch = Scratch::new("review-twice")?;
    let file = board(
        &scratch,
        &task(
            "owner::agent status::review priority::high type::feature slug::moving",
            &["**Title:** Moving", BASELINE, PASSED],
        ),
    )?;
    let before = fs::read(&file)?;
    let out = review(&scratch, "moving")?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(
        out.stderr.contains("'moving' is review, not in-progress"),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn a_backlog_task_does_not_jump_to_review() -> TestResult {
    let scratch = Scratch::new("review-backlog")?;
    let file = board(
        &scratch,
        &task(
            "owner::agent status::backlog priority::high type::feature slug::waiting",
            &["**Title:** Waiting", BASELINE, PASSED],
        ),
    )?;
    let before = fs::read(&file)?;
    let out = review(&scratch, "waiting")?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(
        out.stderr.contains("'waiting' is backlog, not in-progress"),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn an_unknown_slug_is_a_usage_error() -> TestResult {
    let scratch = Scratch::new("review-missing")?;
    let file = board(&scratch, &task(RUNNING, &["**Title:** Wire it"]))?;
    let before = fs::read(&file)?;
    let out = review(&scratch, "never-there")?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr.contains("task not found: never-there"),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn a_trace_extends_the_one_already_there() -> TestResult {
    let scratch = Scratch::new("review-trace-merge")?;
    let file = board(
        &scratch,
        &task(
            RUNNING,
            &[
                "**Title:** Wire it",
                BASELINE,
                PASSED,
                "**Trace:** abc1234 adds the thing",
            ],
        ),
    )?;
    let out = scratch.run(&[
        "review",
        "wire-it",
        "--project",
        "atlas",
        "--trace",
        "def5678 fixes it",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "wire-it: review\n");
    let text = read(&file)?;
    assert!(text.contains("status::review"), "{text}");
    assert!(
        text.contains("  **Trace:** abc1234 adds the thing · def5678 fixes it\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn a_trace_is_created_when_there_is_none() -> TestResult {
    let scratch = Scratch::new("review-trace-new")?;
    let file = board(
        &scratch,
        &task(RUNNING, &["**Title:** Wire it", BASELINE, PASSED]),
    )?;
    let out = scratch.run(&[
        "review",
        "wire-it",
        "--project",
        "atlas",
        "--trace",
        "def5678 fixes it",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(text.contains("status::review"), "{text}");
    assert!(text.contains("  **Trace:** def5678 fixes it\n"), "{text}");
    Ok(())
}

#[test]
fn a_trace_already_there_is_not_appended_again() -> TestResult {
    let scratch = Scratch::new("review-trace-same")?;
    let file = board(
        &scratch,
        &task(
            RUNNING,
            &[
                "**Title:** Wire it",
                BASELINE,
                PASSED,
                "**Trace:** Ran the suite.",
            ],
        ),
    )?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "review",
        "wire-it",
        "--project",
        "atlas",
        "--trace",
        "ran the suite",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert_eq!(
        text,
        before.replace("status::in-progress", "status::review")
    );
    assert!(!text.contains("· ran the suite"), "{text}");
    Ok(())
}
