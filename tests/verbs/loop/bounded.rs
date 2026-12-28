use std::fs;
use std::time::{Duration, Instant};

use super::{contract, log, looped, read, world};
use crate::common::{Out, TestResult, collect};

fn capped(
    scratch: &crate::common::Scratch,
    args: &[&str],
    secs: &str,
) -> Result<Out, Box<dyn std::error::Error>> {
    let mut full = vec!["loop"];
    full.extend_from_slice(args);
    let mut cmd = scratch.cmd(&full);
    cmd.env("MEDHA_LOOP_TIMEOUT", secs);
    collect(&mut cmd)
}

#[test]
fn a_kpi_that_hangs_fails_round_start_at_the_cap() -> TestResult {
    let (scratch, _) = world("loop-kpi-timeout")?;
    fs::write(
        scratch.project_dir("atlas").join("loop.md"),
        contract("0", "up", "400k").replace("cat kpi.txt", "sleep 9999"),
    )?;

    let started = Instant::now();
    let out = capped(&scratch, &["round-start", "--project", "atlas"], "2")?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("the KPI command was still running at 2s and was killed: sleep 9999"),
        "{}",
        out.stderr
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "round-start waited {:?} on a KPI capped at 2s",
        started.elapsed()
    );
    assert!(!log(&scratch).exists());
    Ok(())
}

#[test]
fn a_suite_that_hangs_fails_round_start_at_the_cap() -> TestResult {
    let (scratch, repo) = world("loop-suite-timeout")?;
    fs::write(repo.join("tests").join("run.sh"), "sleep 9999\n")?;

    let started = Instant::now();
    let out = capped(&scratch, &["round-start", "--project", "atlas"], "2")?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("the suite was still running at 2s and was killed: bash tests/run.sh"),
        "{}",
        out.stderr
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    Ok(())
}

#[test]
fn the_suite_is_the_command_the_owner_approved_in_verify() -> TestResult {
    let (scratch, repo) = world("loop-suite-verify")?;
    fs::remove_file(repo.join("tests").join("run.sh"))?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        "written-by: me\ncommand: echo ran > own-suite.txt\n",
    )?;

    let out = looped(&scratch, &["round-start", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stderr.contains(": echo ran > own-suite.txt"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&repo.join("own-suite.txt"))?, "ran\n");
    assert!(
        read(&log(&scratch))?.contains("**Round-baseline:** 1 · exit 0"),
        "{}",
        read(&log(&scratch))?
    );
    Ok(())
}

#[test]
fn a_verify_command_nobody_approved_is_not_run_as_the_suite() -> TestResult {
    let (scratch, repo) = world("loop-suite-unapproved")?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        "written-by: agent\ncommand: echo ran > own-suite.txt\n",
    )?;

    let out = looped(&scratch, &["round-start", "--project", "atlas"])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(out.stderr.contains("is not approved"), "{}", out.stderr);
    assert!(!repo.join("own-suite.txt").exists());
    Ok(())
}
