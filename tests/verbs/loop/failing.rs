use std::fs;

use super::{log, looped, read, world};
use crate::common::TestResult;

#[test]
fn the_suite_is_counted_when_round_end_is_not_given_a_count() -> TestResult {
    let (scratch, repo) = world("loop-suite")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    fs::write(
        repo.join("tests").join("run.sh"),
        "printf 'ok   a\\nFAIL b\\nnot ok 2 c\\nFAILED d\\n'; exit 1\n",
    )?;

    let out = looped(&scratch, &["round-end", "--kpi", "5", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        read(&log(&scratch))?.contains("**Round:** 1 · failing 3 · sha "),
        "{}",
        read(&log(&scratch))?
    );
    Ok(())
}

#[test]
fn a_red_suite_that_names_nothing_still_counts_one() -> TestResult {
    let (scratch, repo) = world("loop-red")?;
    looped(&scratch, &["round-start", "--project", "atlas"])?;
    fs::write(repo.join("tests").join("run.sh"), "echo boom; exit 2\n")?;

    let out = looped(&scratch, &["round-end", "--kpi", "5", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        read(&log(&scratch))?.contains("**Round:** 1 · failing 1 · sha "),
        "{}",
        read(&log(&scratch))?
    );
    Ok(())
}
