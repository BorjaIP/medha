use crate::common::{Scratch, TestResult, note, read};

use super::{SOURCE_RUN, source};

#[test]
fn clone_refuses_a_config_that_is_not_a_harness_spec() -> TestResult {
    let scratch = Scratch::new("bench-config-spec")?;
    let blocks = source(&["**Title:** x", "**Acceptance:** y", SOURCE_RUN]);
    let file = scratch.project("atlas", &note("atlas", "", &blocks))?;
    let before = read(&file)?;
    for config in ["claude-code:sonnet foo", "claude code", "grok:model"] {
        let out = scratch.run(&[
            "bench",
            "clone",
            "src-task",
            "--project",
            "atlas",
            "--configs",
            config,
            "--runs",
            "1",
            "--tag",
            "t",
        ])?;
        assert_eq!(out.code, 4, "{config}: {}{}", out.stdout, out.stderr);
        assert_eq!(read(&file)?, before, "{config}");
    }
    Ok(())
}

#[test]
fn clone_refuses_a_base_that_carries_trailing_text() -> TestResult {
    let scratch = Scratch::new("bench-base-prose")?;
    let run =
        "**Run:** started 2026-12-09 09:00 · base 76d7c63 pinned · outcome passed · sha:abc1234";
    let blocks = source(&["**Title:** x", "**Acceptance:** y", run]);
    let file = scratch.project("atlas", &note("atlas", "", &blocks))?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "bench",
        "clone",
        "src-task",
        "--project",
        "atlas",
        "--configs",
        "hermes:deepseek",
        "--runs",
        "1",
        "--tag",
        "t",
    ])?;
    assert_eq!(out.code, 4, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("76d7c63 pinned"), "{}", out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}
