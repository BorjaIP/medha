use crate::common::{Scratch, TestResult, read};

use super::exec::{RUNNING, board, exec, exec_with};

#[test]
fn a_failed_run_keeps_what_it_was_optimizing_for() -> TestResult {
    let scratch = Scratch::new("exec-optimizing-record")?;
    let file = board(&scratch, RUNNING, &["**Title:** x"])?;
    let out = exec_with(
        &scratch,
        &["--optimizing", "keeping the diff small"],
        &["false"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        read(&file)?.contains("  **Optimizing:** keeping the diff small\n"),
        "{}",
        read(&file)?
    );
    Ok(())
}

#[test]
fn a_value_with_a_newline_cannot_forge_a_block_line() -> TestResult {
    let scratch = Scratch::new("exec-optimizing-injection")?;
    let file = board(&scratch, RUNNING, &["**Title:** x"])?;
    let out = exec_with(
        &scratch,
        &["--optimizing", "small diff\n  **Rejected:** forged"],
        &["false"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains("  **Optimizing:** small diff **Rejected:** forged\n"),
        "{text}"
    );
    assert!(!text.contains("  **Rejected:** forged\n"), "{text}");
    Ok(())
}

#[test]
fn the_next_attempt_reads_what_the_last_was_optimizing_for() -> TestResult {
    let scratch = Scratch::new("exec-optimizing-read")?;
    let _file = board(&scratch, RUNNING, &["**Title:** x"])?;
    exec_with(
        &scratch,
        &["--optimizing", "keeping the diff small"],
        &["false"],
    )?;
    let out = exec(&scratch, &["true"])?;
    let combined = format!("{}{}", out.stdout, out.stderr);
    assert_eq!(
        combined.lines().next(),
        Some("optimizing: keeping the diff small"),
        "{combined}"
    );
    Ok(())
}

#[test]
fn an_unknown_word_is_recorded_and_no_flag_writes_nothing() -> TestResult {
    let scratch = Scratch::new("exec-optimizing-unknown")?;
    let file = board(&scratch, RUNNING, &["**Title:** x"])?;
    exec_with(&scratch, &["--optimizing", "unknown"], &["false"])?;
    assert!(
        read(&file)?.contains("  **Optimizing:** unknown\n"),
        "{}",
        read(&file)?
    );
    let plain = Scratch::new("exec-optimizing-absent")?;
    let plain_file = board(&plain, RUNNING, &["**Title:** x"])?;
    exec(&plain, &["false"])?;
    assert!(
        !read(&plain_file)?.contains("**Optimizing:**"),
        "{}",
        read(&plain_file)?
    );
    Ok(())
}
