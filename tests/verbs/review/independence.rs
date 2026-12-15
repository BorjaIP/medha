use crate::common::{TestResult, read, task};

use super::{BASELINE, RUNNING, board};

const BUILT: &str =
    "**Run:** started 2026-12-09 09:00 · harness claude-code:opus · outcome passed · sha:abc1234";

fn fixture(
    tag: &str,
) -> Result<(crate::common::Scratch, std::path::PathBuf), Box<dyn std::error::Error>> {
    let scratch = crate::common::Scratch::new(tag)?;
    let file = board(
        &scratch,
        &task(
            RUNNING,
            &[
                "**Title:** Wire it",
                BASELINE,
                BUILT,
                "**Trace:** abc1234 adds it",
            ],
        ),
    )?;
    Ok((scratch, file))
}

fn reviewed_with(
    scratch: &crate::common::Scratch,
    extra: &[&str],
) -> Result<crate::common::Out, Box<dyn std::error::Error>> {
    let mut args = vec!["review", "wire-it", "--project", "atlas"];
    args.extend_from_slice(extra);
    scratch.run(&args)
}

#[test]
fn the_same_model_is_not_independent_and_names_the_two_fields() -> TestResult {
    let (scratch, file) = fixture("review-same-model")?;
    let out = reviewed_with(&scratch, &["--model", "claude-code:opus"])?;
    assert_eq!(out.code, 21, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("review_model::claude-code:opus matches review_of::claude-code:opus")
    );
    let text = read(&file)?;
    assert!(text.contains("status::review"));
    assert!(text.contains("review_model::claude-code:opus review_of::claude-code:opus"));
    Ok(())
}

#[test]
fn a_different_model_passes_and_is_recorded() -> TestResult {
    let (scratch, file) = fixture("review-other-model")?;
    let out = reviewed_with(&scratch, &["--model", "codex:gpt-5"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(read(&file)?.contains("review_model::codex:gpt-5 review_of::claude-code:opus"));
    Ok(())
}

#[test]
fn the_override_flag_gives_the_pass_exit_and_keeps_the_pairing() -> TestResult {
    let (scratch, file) = fixture("review-override")?;
    let out = reviewed_with(
        &scratch,
        &["--model", "claude-code:opus", "--allow-same-model"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(read(&file)?.contains("review_of::claude-code:opus"));
    Ok(())
}

#[test]
fn a_model_outside_the_vocabulary_is_refused_before_anything_is_written() -> TestResult {
    let (scratch, file) = fixture("review-bad-model")?;
    let before = read(&file)?;
    let out = reviewed_with(&scratch, &["--model", "grok"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn lint_rejects_a_pairing_outside_the_vocabulary() -> TestResult {
    let (scratch, file) = fixture("review-lint")?;
    reviewed_with(&scratch, &["--model", "codex"])?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    let scratch = crate::common::Scratch::new("review-lint-bad")?;
    let line = format!("{RUNNING} review_model::grok");
    let file = board(&scratch, &task(&line, &["**Title:** Wire it"]))?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert_ne!(out.code, 0);
    assert!(format!("{}{}", out.stdout, out.stderr).contains("review_model::grok"));
    Ok(())
}

#[test]
fn score_reports_independence_as_its_own_rate_with_n() -> TestResult {
    let (scratch, _) = fixture("review-score")?;
    reviewed_with(&scratch, &["--model", "codex"])?;
    let out = scratch.run(&["score", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.contains("verifier independence  100% (n=1)"),
        "{}",
        out.stdout
    );
    Ok(())
}
