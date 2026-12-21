use std::fs;

use super::{at, contract, log, looped, read, world};
use crate::common::{Scratch, TestResult};

fn with_plateau(
    tag: &str,
    line: &str,
) -> Result<(Scratch, std::path::PathBuf), Box<dyn std::error::Error>> {
    let (scratch, repo) = world(tag)?;
    fs::write(
        scratch.project_dir("atlas").join("loop.md"),
        contract("0", "up", "1000").replace(
            "gates: [plan, review]\n",
            &format!("gates: [plan, review]\nplateau: {line}\n"),
        ),
    )?;
    Ok((scratch, repo))
}

fn iterate(scratch: &Scratch, minute: u32) -> TestResult {
    let out = at(
        scratch,
        &format!("2026-12-09 10:{minute:02}"),
        &["iter-end", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    Ok(())
}

#[test]
fn iter_end_appends_one_reading_to_the_open_round() -> TestResult {
    let (scratch, repo) = with_plateau("loop-iter-line", "3")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;

    let out = at(
        &scratch,
        "2026-12-09 10:01",
        &["iter-end", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "iter 1 · kpi 5 · ok\n");

    fs::write(repo.join("kpi.txt"), "7\n")?;
    let out = at(
        &scratch,
        "2026-12-09 10:02",
        &["iter-end", "--project", "atlas"],
    )?;
    assert_eq!(out.stdout, "iter 2 · kpi 7 · ok\n");

    let rounds = read(&log(&scratch))?;
    assert!(
        rounds.contains("**Iter:** 1 · 2026-12-09 10:01 · kpi 5 · ok\n"),
        "{rounds}"
    );
    assert!(
        rounds.contains("**Iter:** 2 · 2026-12-09 10:02 · kpi 7 · ok\n"),
        "{rounds}"
    );
    Ok(())
}

#[test]
fn iter_end_needs_an_open_round() -> TestResult {
    let (scratch, _) = with_plateau("loop-iter-closed", "3")?;
    let out = looped(&scratch, &["iter-end", "--project", "atlas"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);

    looped(&scratch, &["round-start", "--project", "atlas"])?;
    looped(
        &scratch,
        &[
            "round-end",
            "--kpi",
            "5",
            "--failing",
            "0",
            "--project",
            "atlas",
        ],
    )?;
    let out = looped(&scratch, &["iter-end", "--project", "atlas"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("already ended"), "{}", out.stderr);
    assert!(!read(&log(&scratch))?.contains("**Iter:**"));
    Ok(())
}

#[test]
fn a_non_numeric_kpi_is_recorded_as_unreadable_and_does_not_move() -> TestResult {
    let (scratch, repo) = with_plateau("loop-iter-unreadable", "2")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    fs::write(repo.join("kpi.txt"), "n/a\n")?;

    let out = at(
        &scratch,
        "2026-12-09 10:01",
        &["iter-end", "--project", "atlas"],
    )?;
    assert_eq!(out.stdout, "iter 1 · kpi unreadable · ok\n");
    iterate(&scratch, 2)?;

    let out = at(
        &scratch,
        "2026-12-09 10:05",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 21, "{}", out.stderr);
    assert_eq!(out.stdout, "stop plateau · unreadable,unreadable\n");
    Ok(())
}

#[test]
fn three_flat_readings_are_a_plateau() -> TestResult {
    let (scratch, _) = with_plateau("loop-iter-plateau", "3")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    iterate(&scratch, 1)?;
    iterate(&scratch, 2)?;

    let out = at(
        &scratch,
        "2026-12-09 10:05",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "go\n");

    iterate(&scratch, 3)?;
    let out = at(
        &scratch,
        "2026-12-09 10:05",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 21, "{}", out.stderr);
    assert_eq!(out.stdout, "stop plateau · 5,5,5\n");

    let out = at(
        &scratch,
        "2026-12-09 10:06",
        &["stop", "plateau", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        read(&scratch.project_dir("atlas").join("loop.md"))?
            .contains("**Stop:** plateau · 2026-12-09 10:06 · 5,5,5\n")
    );
    Ok(())
}

#[test]
fn a_moving_kpi_is_not_a_plateau() -> TestResult {
    let (scratch, repo) = with_plateau("loop-iter-moving", "3")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    for (minute, value) in [(1, "5"), (2, "6"), (3, "7")] {
        fs::write(repo.join("kpi.txt"), format!("{value}\n"))?;
        iterate(&scratch, minute)?;
    }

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
fn a_single_numeric_reading_after_unreadable_ones_is_not_a_plateau() -> TestResult {
    let (scratch, repo) = with_plateau("loop-iter-recovering", "3")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    fs::write(repo.join("kpi.txt"), "n/a\n")?;
    iterate(&scratch, 1)?;
    iterate(&scratch, 2)?;
    fs::write(repo.join("kpi.txt"), "7\n")?;
    iterate(&scratch, 3)?;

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
fn without_a_plateau_key_flat_readings_never_stop() -> TestResult {
    let (scratch, _) = world("loop-iter-no-key")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    for minute in 1..=4 {
        iterate(&scratch, minute)?;
    }
    let out = at(
        &scratch,
        "2026-12-09 10:05",
        &["check", "--project", "atlas"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    Ok(())
}

#[test]
fn a_plateau_that_is_not_an_integer_of_two_or_more_is_refused() -> TestResult {
    for value in ["1", "0", "x", "2.5", "-3"] {
        let (scratch, _) = with_plateau("loop-iter-invalid", value)?;
        let out = looped(&scratch, &["kpi", "--project", "atlas"])?;
        assert_eq!(out.code, 4, "{value}: {}", out.stderr);
        assert!(
            out.stderr
                .contains(&format!("plateau: \"{value}\" is not an integer >= 2")),
            "{value}: {}",
            out.stderr
        );
    }
    Ok(())
}
