use crate::common::{Scratch, TestResult, note, task};

const TASK: &str = "owner::agent status::backlog priority::low type::fix slug::one";

fn atlas(tag: &str, fields: &str) -> Result<Scratch, Box<dyn std::error::Error>> {
    let s = Scratch::new(tag)?;
    s.project(
        "atlas",
        &note("atlas", "", &task(fields, &["**Title:** one"])),
    )?;
    Ok(s)
}

#[test]
fn a_transcript_folder_is_not_a_broken_project() -> TestResult {
    let s = atlas("status-sessions", TASK)?;
    std::fs::create_dir_all(s.project_dir("sessions").join("hermes"))?;
    let out = s.run(&["status"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.contains("not a project: sessions"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn a_folder_with_notes_and_no_board_fails() -> TestResult {
    let s = atlas("status-orphan", TASK)?;
    std::fs::create_dir_all(s.project_dir("orphan").join("notes"))?;
    let out = s.run(&["status"])?;
    assert_eq!(out.code, 1, "{}", out.stdout);
    assert!(out.stderr.contains("problem: orphan"), "{}", out.stderr);
    Ok(())
}

#[test]
fn an_invalid_status_fails() -> TestResult {
    let s = atlas("status-invalid", &TASK.replace("backlog", "someday"))?;
    assert_eq!(s.run(&["status"])?.code, 1);
    Ok(())
}

#[test]
fn an_external_blocker_is_named() -> TestResult {
    let fields = format!("{TASK} blocked_by::external:publisher");
    let out = atlas("status-world", &fields)?.run(&["status"])?;
    assert!(
        out.stdout.contains("external:publisher holds atlas/one"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn a_malformed_log_date_is_skipped() -> TestResult {
    let s = atlas("status-date", TASK)?;
    let logs = s.project_dir("atlas").join("logs");
    std::fs::create_dir_all(&logs)?;
    std::fs::write(
        logs.join("2026-12.md"),
        "- 2026-99-99 \u{b7} done \u{b7} one\n",
    )?;
    let out = s.run(&["status"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    Ok(())
}
