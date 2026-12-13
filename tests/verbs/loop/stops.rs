use std::fs;
use std::time::{Duration, Instant};

use super::{at, contract, log, looped, read, world};
use crate::common::{Scratch, TestResult, collect};

fn with_stop(tag: &str, line: &str) -> Result<Scratch, Box<dyn std::error::Error>> {
    let (scratch, _) = world(tag)?;
    fs::write(
        scratch.project_dir("atlas").join("loop.md"),
        contract("0", "up", "1000").replace(
            "gates: [plan, review]\n",
            &format!("gates: [plan, review]\nstop: {line}\n"),
        ),
    )?;
    Ok(scratch)
}

#[test]
fn a_stop_line_that_hangs_is_a_condition_not_met() -> TestResult {
    let scratch = with_stop("loop-goal-timeout", "sleep 30")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;

    let started = Instant::now();
    let mut cmd = scratch.cmd(&["loop", "check", "--project", "atlas"]);
    cmd.env("MEDHA_LOOP_TIMEOUT", "1");
    let out = collect(&mut cmd)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "go\n");
    assert!(
        out.stderr.contains("the stop line was still running at 1s"),
        "{}",
        out.stderr
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "check waited {:?} on a stop line capped at 1s",
        started.elapsed()
    );
    Ok(())
}

#[test]
fn the_goal_line_still_decides_the_loop() -> TestResult {
    for (line, code, stdout) in [("true", 19, "stop goal · true\n"), ("false", 0, "go\n")] {
        let scratch = with_stop(&format!("loop-goal-{line}"), line)?;
        looped(&scratch, &["round-start", "--project", "atlas"])?;
        let out = at(
            &scratch,
            "2026-12-09 10:05",
            &["check", "--project", "atlas"],
        )?;
        assert_eq!(out.code, code, "{line}: {}", out.stderr);
        assert_eq!(out.stdout, stdout, "{line}");
        assert!(out.stderr.is_empty(), "{line}: {}", out.stderr);
    }

    let (scratch, _) = world("loop-goal-none")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    let out = at(
        &scratch,
        "2026-12-09 10:05",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "go\n");
    Ok(())
}

#[test]
fn the_budget_stops_the_round_with_its_own_code() -> TestResult {
    let (scratch, _) = world("loop-budget")?;
    fs::write(
        scratch.project_dir("atlas").join("loop.md"),
        contract("0", "up", "1000"),
    )?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    fs::write(
        log(&scratch),
        format!(
            "{}**Budget:** spent 1000 tokens, 2 calls, 1 turns, peak 900, 3s · x · 2026-12-09 10:01\n",
            read(&log(&scratch))?
        ),
    )?;

    let out = at(
        &scratch,
        "2026-12-09 10:05",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 10, "{}", out.stderr);
    assert_eq!(out.stdout, "stop budget-tokens · 1000/1000\n");

    let out = at(
        &scratch,
        "2026-12-09 10:06",
        &["stop", "budget-tokens", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "stopped: budget-tokens · 1000/1000\n");
    assert!(
        read(&scratch.project_dir("atlas").join("loop.md"))?
            .contains("**Stop:** budget-tokens · 2026-12-09 10:06 · 1000/1000\n")
    );
    Ok(())
}

#[test]
fn three_counts_that_do_not_shrink_are_a_stall() -> TestResult {
    let (scratch, _) = world("loop-stall")?;
    for _ in 0..3 {
        looped(&scratch, &["round-start", "--project", "atlas"])?;
        looped(
            &scratch,
            &[
                "round-end",
                "--kpi",
                "5",
                "--failing",
                "4",
                "--project",
                "atlas",
            ],
        )?;
    }

    let out = at(
        &scratch,
        "2026-12-09 10:05",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 14, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "stop stall · 4,4,4 · 2 rounds without shrinking\n"
    );
    Ok(())
}

#[test]
fn a_kpi_that_moves_against_its_direction_is_a_regression() -> TestResult {
    let (scratch, _) = world("loop-regression")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    looped(
        &scratch,
        &[
            "round-end",
            "--kpi",
            "4",
            "--failing",
            "0",
            "--project",
            "atlas",
        ],
    )?;

    let out = at(
        &scratch,
        "2026-12-09 10:02",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 15, "{}", out.stderr);
    assert_eq!(out.stdout, "stop regression · 4/5\n");
    Ok(())
}
