use std::fs;

use serde_json::Value;

use crate::common::{Scratch, TestResult, read, task};

use super::{board, running, verify};

#[test]
fn a_pass_is_stamped_logged_and_summarised() -> TestResult {
    let scratch = Scratch::new("verify-pass")?;
    let file = board(&scratch, "echo hi", &running(&["**Title:** Wire it"]))?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout
            .starts_with("wire-it: passed in 0s (rc=0, checks 1/1, log .verify/wire-it.log, sha ")
            && out.stdout.contains(")\nwire-it: judged sha:none\n"),
        "{}",
        out.stdout
    );
    assert!(out.stderr.contains("stamping sha:none"), "{}", out.stderr);
    assert!(
        out.stderr
            .contains("--- last lines of the acceptance command ---\n--- check command ---\nhi\n"),
        "{}",
        out.stderr
    );
    let text = read(&file)?;
    assert!(
        text.contains("  **Title:** Wire it\n")
            && text.contains(
                "  **Run:** verified 2026-12-09 10:00 · ended 2026-12-09 10:00 · outcome passed · sha:none · confidence 65 · checks:1/1\n"
            ),
        "{text}"
    );
    assert_eq!(
        read(
            &scratch
                .project_dir("atlas")
                .join(".verify")
                .join("wire-it.log")
        )?,
        "--- check command ---\nhi\n"
    );
    let tmp: Vec<_> = fs::read_dir(scratch.project_dir("atlas").join(".verify"))?.collect();
    assert_eq!(tmp.len(), 2, "a scratch file was left behind: {tmp:?}");
    let rows: Value = serde_json::from_str(&read(
        &scratch
            .project_dir("atlas")
            .join(".verify")
            .join("wire-it.json"),
    )?)?;
    assert_eq!(rows["checks"][0]["id"], "command");
    assert_eq!(rows["checks"][0]["evidence"]["rc"], 0);
    Ok(())
}

#[test]
fn a_failure_exits_5_and_still_prints_the_receipt() -> TestResult {
    let scratch = Scratch::new("verify-fail")?;
    let file = board(
        &scratch,
        "echo boom; echo bang >&2; exit 3",
        &running(&[
            "**Title:** Wire it",
            "**Run:** started 2026-12-01 09:00 · outcome passed · sha:abc1234",
        ]),
    )?;
    let out = verify(&scratch, &["--json"])?;
    assert_eq!(out.code, 5, "{}", out.stderr);
    let json: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(
        (json["outcome"].clone(), json["exit_code"].clone()),
        ("failed".into(), 3.into())
    );
    assert_eq!(json["log_path"], ".verify/wire-it.log");
    assert_eq!(
        json["boundary_violations"].as_array().map(Vec::len),
        Some(0)
    );
    assert!(out.stderr.contains("boom\nbang\n"), "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains(
            "**Run:** started 2026-12-01 09:00 · ended 2026-12-09 10:00 · outcome failed · sha:none · confidence 0 · checks:0/1\n"
        ),
        "{text}"
    );
    assert_eq!(text.matches("outcome").count(), 1);
    Ok(())
}

#[test]
fn a_pass_records_the_end_of_the_run_so_the_bench_reports_hours() -> TestResult {
    let scratch = Scratch::new("verify-ended")?;
    let file = board(
        &scratch,
        "true",
        &task(
            "owner::agent status::in-progress priority::high type::feature slug::wire-it bench::wave variant::sonnet",
            &[
                "**Title:** Wire it",
                "**Baseline:** red · exit 1 · no-git · 2026-12-09 08:00 · `false`",
                "**Run:** started 2026-12-09 08:00 · repo /r · branch main",
            ],
        ),
    )?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains(
            "**Run:** started 2026-12-09 08:00 · ended 2026-12-09 10:00 · repo /r · branch main · outcome passed"
        ),
        "{text}"
    );
    assert_eq!(text.matches("ended ").count(), 1, "{text}");
    let report = scratch.run(&["bench", "report", "--tag", "wave", "--project", "atlas"])?;
    assert_eq!(report.code, 0, "{}{}", report.stdout, report.stderr);
    assert!(
        report
            .stdout
            .contains("sonnet | 1 | 2.0 | 100% | 65 | - | 0"),
        "{}",
        report.stdout
    );
    Ok(())
}

#[test]
fn dry_run_says_what_would_run_and_creates_nothing() -> TestResult {
    let scratch = Scratch::new("verify-dry")?;
    let file = board(&scratch, "make check", &running(&["**Title:** Wire it"]))?;
    let before = fs::read(&file)?;
    let out = verify(&scratch, &["--dry-run"])?;
    assert_eq!(out.code, 0);
    assert!(
        out.stdout.starts_with("would run in ") && out.stdout.ends_with(":\n  make check\n"),
        "{}",
        out.stdout
    );
    let json: Value = serde_json::from_str(&verify(&scratch, &["--dry-run", "--json"])?.stdout)?;
    assert_eq!(
        (json["dry_run"].clone(), json["command"].clone()),
        (true.into(), "make check".into())
    );
    assert_eq!(fs::read(&file)?, before);
    assert!(!scratch.project_dir("atlas").join(".verify").exists());
    Ok(())
}

#[test]
fn a_command_that_outlives_the_cap_is_killed_and_fails() -> TestResult {
    let scratch = Scratch::new("verify-timeout")?;
    let file = board(&scratch, "sleep 30", &running(&["**Title:** Wire it"]))?;
    let started = std::time::Instant::now();
    let mut cmd = scratch.cmd(&["verify", "wire-it", "--project", "atlas"]);
    let out = crate::common::collect(cmd.env("MEDHA_VERIFY_TIMEOUT", "1"))?;
    assert!(
        started.elapsed().as_secs() < 20,
        "the command was not killed"
    );
    assert_eq!(out.code, 5, "{}", out.stderr);
    assert!(read(&file)?.contains("outcome failed"));
    Ok(())
}

#[test]
fn the_receipt_goes_on_the_last_run_and_the_first_is_left_alone() -> TestResult {
    let scratch = Scratch::new("verify-last-run")?;
    let first =
        "**Run:** started 2026-12-01 09:00 · ended 2026-12-01 10:00 · outcome failed · sha:abc1234";
    let file = board(
        &scratch,
        "echo hi",
        &running(&[
            "**Title:** Wire it",
            first,
            "**Run:** started 2026-12-09 09:30 · checkout-free",
        ]),
    )?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    let runs: Vec<&str> = text
        .lines()
        .map(str::trim_start)
        .filter(|line| line.starts_with("**Run:**"))
        .collect();
    assert_eq!(runs.len(), 2, "{text}");
    assert_eq!(runs[0], first, "{text}");
    assert!(
        runs[1].starts_with(
            "**Run:** started 2026-12-09 09:30 · ended 2026-12-09 10:00 · checkout-free · outcome passed"
        ),
        "{text}"
    );
    Ok(())
}
