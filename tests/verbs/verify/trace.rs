use std::fs;

use crate::common::{Scratch, TestResult, read};

use super::{board, running, verify};

const PASS: &str = "- 2026-12-09 10:00 · wire-it · `echo hi` · cmd:CMD · rc 0 · 0s · sha:none · log:LOGSHA · passed\n";

fn runs_of(scratch: &Scratch) -> Result<String, Box<dyn std::error::Error>> {
    read(&scratch.project_dir("atlas").join("verify.md"))
}

#[test]
fn a_run_appends_one_line_under_a_new_runs_heading() -> TestResult {
    let scratch = Scratch::new("verify-trace-new")?;
    board(&scratch, "echo hi", &running(&["**Title:** Wire it"]))?;
    assert_eq!(verify(&scratch, &[])?.code, 0);
    let text = runs_of(&scratch)?;
    let (head, tail) = text.split_once("\n## Runs\n").ok_or(text.clone())?;
    assert_eq!(head, "written-by: me\ncommand: echo hi\n");
    let cmd = tail
        .split("cmd:")
        .nth(1)
        .map(|rest| &rest[..12])
        .ok_or("no cmd")?;
    let log = tail
        .split("log:")
        .nth(1)
        .map(|rest| &rest[..12])
        .ok_or("no log")?;
    assert_eq!(tail, PASS.replace("CMD", cmd).replace("LOGSHA", log));
    Ok(())
}

#[test]
fn a_failure_is_logged_and_keeps_the_runs_before_it_and_the_text_after() -> TestResult {
    let scratch = Scratch::new("verify-trace-more")?;
    board(&scratch, "exit 3", &running(&["**Title:** Wire it"]))?;
    let verify_md = scratch.project_dir("atlas").join("verify.md");
    assert_eq!(verify(&scratch, &[])?.code, 5);
    fs::write(
        &verify_md,
        format!("{}\n\n## Notes\nkept\n", read(&verify_md)?.trim_end()),
    )?;
    assert_eq!(verify(&scratch, &[])?.code, 5);
    let text = read(&verify_md)?;
    let lines: Vec<&str> = text.lines().collect();
    let at = lines
        .iter()
        .position(|l| *l == "## Runs")
        .ok_or("no heading")?;
    assert!(lines[at + 1].contains("`exit 3` · cmd:") && lines[at + 1].contains("· rc 3 · "));
    assert!(lines[at + 2].ends_with(" · failed"), "{text}");
    assert_eq!(&lines[at + 3..], ["", "## Notes", "kept"], "{text}");
    assert_eq!(text.matches("## Runs").count(), 1);
    Ok(())
}

#[test]
fn a_dry_run_leaves_the_trace_alone() -> TestResult {
    let scratch = Scratch::new("verify-trace-dry")?;
    board(&scratch, "echo hi", &running(&["**Title:** Wire it"]))?;
    assert_eq!(verify(&scratch, &["--dry-run"])?.code, 0);
    assert!(!runs_of(&scratch)?.contains("## Runs"));
    Ok(())
}
