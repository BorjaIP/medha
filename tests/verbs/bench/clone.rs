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
