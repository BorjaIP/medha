use std::fs;

use super::{at, contract, log, looped, read, world};
use crate::common::TestResult;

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
            "{}**Budget:** spent 1000 tokens, 2 calls, 3s · x · 2026-12-09 10:01\n",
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
