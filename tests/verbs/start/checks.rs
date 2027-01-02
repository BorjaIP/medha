use std::fs;

use crate::common::{Scratch, TestResult, note, read, task};

use super::WIRED;

fn check_lines(text: &str) -> String {
    text.lines()
        .filter(|line| line.trim_start().starts_with("**Check:**"))
        .map(str::to_owned)
        .collect::<Vec<_>>()
        .join("\n")
}

fn baseline(text: &str) -> String {
    text.lines()
        .find(|line| line.trim_start().starts_with("**Baseline:**"))
        .map(|line| line.trim_start().to_owned())
        .unwrap_or_default()
}

#[test]
fn a_start_freezes_the_checks_and_keeps_them_byte_for_byte() -> TestResult {
    let scratch = Scratch::new("start-checks")?;
    let tasks = task(
        WIRED,
        &[
            "**Title:** Wire it",
            "**Acceptance:** 1. `cargo fmt` exits 0.",
            "**Check:** id: fmt · kind: command · run: cargo fmt",
        ],
    );
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        "## Checks\n- id: guide · kind: file-exists · path: docs/a.md\n\n## Runs\n",
    )?;
    let out = scratch.run(&["start", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    let frozen = baseline(&text);
    let digest = frozen.rsplit(" · checks:").next().unwrap_or_default();
    assert_eq!(digest.len(), 12, "{frozen}");
    assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()), "{frozen}");
    assert!(
        frozen.starts_with(
            "**Baseline:** skipped · no acceptance command · 2026-12-09 10:00 · checks:"
        ),
        "{frozen}"
    );
    let kept = check_lines(&text);
    assert_eq!(
        kept, "  **Check:** id: fmt · kind: command · run: cargo fmt",
        "{text}"
    );
    let out = scratch.run(&[
        "block",
        "wire-it",
        "--project",
        "atlas",
        "--reason",
        "waiting on the design",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(check_lines(&read(&file)?), kept, "a rewrite moved the line");
    Ok(())
}

#[test]
fn a_baseline_over_a_section_runs_its_commands_and_stops_red() -> TestResult {
    let scratch = Scratch::new("start-checks-baseline")?;
    let tasks = task(WIRED, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        "written-by: me\n\n## Checks\n- id: one · kind: command · run: true\n\
         - id: two · kind: command · run: exit 4\n\
         - id: three · kind: command · run: true\n",
    )?;
    let out = scratch.run(&["start", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let frozen = baseline(&read(&file)?);
    assert!(
        frozen.starts_with("**Baseline:** red · exit 4 · "),
        "{frozen}"
    );
    assert!(frozen.contains(" · `3 checks` · checks:"), "{frozen}");
    Ok(())
}

#[test]
fn the_digest_follows_the_checks_and_nothing_else() -> TestResult {
    let scratch = Scratch::new("start-checks-digest")?;
    let mut seen = Vec::new();
    for check in [
        "id: fmt · kind: command · run: cargo fmt",
        "id: fmt · kind: command · run: cargo fmt --all",
        "kind: command · id: fmt · run: cargo fmt --all",
    ] {
        let tasks = task(
            WIRED,
            &["**Title:** Wire it", &format!("**Check:** {check}")],
        );
        let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
        let out = scratch.run(&["start", "wire-it", "--project", "atlas"])?;
        assert_eq!(out.code, 0, "{check}: {}", out.stderr);
        let frozen = baseline(&read(&file)?);
        seen.push(
            frozen
                .rsplit(" · checks:")
                .next()
                .unwrap_or_default()
                .to_owned(),
        );
    }
    assert_eq!(seen[1], seen[2], "key order is not a change");
    assert_ne!(seen[0], seen[1], "the command is");
    Ok(())
}
