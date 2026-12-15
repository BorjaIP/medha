use std::fs;

use crate::common::{Scratch, TestResult, read};

fn project_dir(scratch: &Scratch) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let dir = scratch.project_dir("atlas");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[test]
fn a_flag_after_the_text_is_not_logged_as_text() -> TestResult {
    let scratch = Scratch::new("log-flag")?;
    let dir = project_dir(&scratch)?;
    let vault = scratch.vault.display().to_string();
    let out = scratch.run(&[
        "log",
        "event",
        &dir.display().to_string(),
        "review",
        "run-the-thing",
        "one line",
        "--vault",
        &vault,
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let log = read(&scratch.project_dir("atlas").join("logs").join("2026-12.md"))?;
    assert!(log.contains("one line"), "{log}");
    assert!(!log.contains("--vault"), "{log}");
    Ok(())
}

#[test]
fn unquoted_words_are_joined_with_spaces() -> TestResult {
    let scratch = Scratch::new("log-join")?;
    let dir = project_dir(&scratch)?;
    let out = scratch.run(&[
        "log",
        "event",
        &dir.display().to_string(),
        "review",
        "run-the-thing",
        "one",
        "line",
        "--vault",
        &scratch.vault.display().to_string(),
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let log = read(&scratch.project_dir("atlas").join("logs").join("2026-12.md"))?;
    assert!(log.contains("· one line\n"), "{log}");
    assert!(!log.contains("--vault"), "{log}");
    Ok(())
}
