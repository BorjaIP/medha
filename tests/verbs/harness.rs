use std::fs;
use std::path::PathBuf;

use crate::common::{Scratch, TestResult, collect};

fn config(scratch: &Scratch, text: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let file = scratch.root.join("config").join("medha").join("config.md");
    fs::write(&file, text)?;
    Ok(file)
}

fn with_vault(scratch: &Scratch, extra: &str) -> String {
    format!("---\nvault: {}\n{extra}---\n", scratch.vault.display())
}

#[test]
fn the_order_is_printed_with_its_position_and_whether_the_binary_is_installed() -> TestResult {
    let scratch = Scratch::new("harness-order")?;
    let bin = scratch.root.join("bin");
    fs::create_dir_all(&bin)?;
    let mut cmd = scratch.cmd(&["harness"]);
    cmd.env("PATH", &bin);
    let out = collect(&mut cmd)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "claude-code\t1\tfalse\nhermes\t2\tfalse\ncodex\t3\tfalse\n"
    );

    fs::write(
        bin.join(format!("hermes{}", std::env::consts::EXE_SUFFIX)),
        "",
    )?;
    let mut cmd = scratch.cmd(&["harness"]);
    cmd.env("PATH", &bin);
    let out = collect(&mut cmd)?;
    assert_eq!(
        out.stdout,
        "claude-code\t1\tfalse\nhermes\t2\ttrue\ncodex\t3\tfalse\n"
    );
    Ok(())
}

#[test]
fn the_config_line_decides_the_order() -> TestResult {
    let scratch = Scratch::new("harness-config")?;
    config(
        &scratch,
        &with_vault(&scratch, "harnesses: codex, claude-code\n"),
    )?;
    let mut cmd = scratch.cmd(&["harness"]);
    cmd.env("PATH", scratch.root.join("nobody-here"));
    let out = collect(&mut cmd)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "codex\t1\tfalse\nclaude-code\t2\tfalse\n");
    Ok(())
}

#[test]
fn set_rewrites_only_the_harnesses_line() -> TestResult {
    let scratch = Scratch::new("harness-set")?;
    let before = with_vault(
        &scratch,
        "harnesses: claude-code, hermes  # the two here\ndelivery: single PR\n",
    );
    let file = config(&scratch, &before)?;
    let out = scratch.run(&["harness", "set", "codex", "claude-code"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let after = fs::read_to_string(&file)?;
    assert_eq!(
        after,
        before.replace("claude-code, hermes", "codex, claude-code")
    );
    Ok(())
}

#[test]
fn set_leaves_one_harnesses_line_and_it_is_the_one_read_back() -> TestResult {
    for extra in [
        "harnesses: hermes\ndelivery:\nharnesses: claude-code\n",
        "harnesses: hermes#1\n",
    ] {
        let scratch = Scratch::new("harness-duplicate")?;
        let file = config(&scratch, &with_vault(&scratch, extra))?;
        let out = scratch.run(&["harness", "set", "codex"])?;
        assert_eq!(out.code, 0, "{}", out.stderr);
        let after = fs::read_to_string(&file)?;
        assert_eq!(after.matches("harnesses:").count(), 1, "{after}");
        let mut cmd = scratch.cmd(&["harness"]);
        cmd.env("PATH", scratch.root.join("nobody-here"));
        assert_eq!(collect(&mut cmd)?.stdout, "codex\t1\tfalse\n", "{after}");
    }
    Ok(())
}

#[test]
fn an_unknown_name_is_refused_with_the_known_names() -> TestResult {
    let scratch = Scratch::new("harness-unknown")?;
    let out = scratch.run(&["harness", "set", "claude-code, robot"])?;
    assert_eq!(out.code, 4);
    assert!(
        out.stderr.contains("unknown harness robot"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("known: claude-code, hermes, codex"),
        "{}",
        out.stderr
    );
    Ok(())
}
