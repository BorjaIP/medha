use std::fs;

use serde_json::Value;

use crate::common::{Scratch, TestResult, note, task};

mod checks;

fn dry_run(
    scratch: &Scratch,
    verify_md: &str,
    frontmatter: &str,
) -> Result<Value, Box<dyn std::error::Error>> {
    let tasks = task(
        "owner::agent status::in-progress priority::high type::feature slug::x",
        &["**Title:** x"],
    );
    scratch.project("atlas", &note("atlas", frontmatter, &tasks))?;
    fs::write(scratch.project_dir("atlas").join("verify.md"), verify_md)?;
    let out = scratch.run(&["verify", "x", "--project", "atlas", "--dry-run", "--json"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    Ok(serde_json::from_str(&out.stdout)?)
}

#[test]
fn the_command_is_the_first_line_that_is_not_a_comment() -> TestResult {
    let scratch = Scratch::new("acceptance-command")?;
    let json = dry_run(
        &scratch,
        "written-by: me\n# command: no\n  # command: no\n  command :  cargo test --locked  \ncommand: later\n",
        "",
    )?;
    assert_eq!(json["command"], "cargo test --locked");
    Ok(())
}

#[test]
fn the_command_runs_in_the_repo_the_project_declares() -> TestResult {
    let scratch = Scratch::new("acceptance-dir")?;
    let project = fs::canonicalize(scratch.project_dir("atlas"))
        .unwrap_or_else(|_| scratch.project_dir("atlas"));
    fs::create_dir_all(project.join("code"))?;
    fs::create_dir_all(scratch.root.join("elsewhere"))?;
    let cases = [
        ("", project.display().to_string()),
        ("repo: code\n", project.join("code").display().to_string()),
        (
            &format!("repo: {}\n", scratch.root.join("elsewhere").display())[..],
            scratch.root.join("elsewhere").display().to_string(),
        ),
    ];
    for (frontmatter, want) in cases {
        let json = dry_run(&scratch, "written-by: me\ncommand: true\n", frontmatter)?;
        assert_eq!(json["run_dir"], want.as_str(), "{frontmatter}");
    }
    Ok(())
}

const GREEN: &str = "**Baseline:** green · exit 0 · abc1234 · 2026-12-09 10:00 · `cargo test`";

fn board(
    scratch: &Scratch,
    blocks: &[&str],
    verify_md: Option<&str>,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let tasks = task(
        "owner::agent status::review priority::high type::feature slug::x",
        blocks,
    );
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    if let Some(text) = verify_md {
        fs::write(scratch.project_dir("atlas").join("verify.md"), text)?;
    }
    Ok(file)
}

#[test]
fn the_receipt_reports_the_command_the_dir_and_the_baseline() -> TestResult {
    let scratch = Scratch::new("acceptance-report")?;
    let file = board(
        &scratch,
        &[GREEN, "**Trace:** commit abc1234"],
        Some("command: cargo test\n"),
    )?;
    let out = scratch.run(&["acceptance", "x", "--project", "atlas", "--json"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(json["command"], "cargo test");
    assert_eq!(json["baseline"], GREEN.trim_start_matches("**Baseline:** "));
    assert_eq!(json["status"], "review");
    assert_eq!(json["slug"], "x");
    assert_eq!(json["project"], "atlas");
    assert_eq!(json["path"], file.display().to_string());

    let positional = file.display().to_string();
    let out = scratch.run(&["acceptance", &positional, "x"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("x: cargo test\n"), "{}", out.stdout);
    assert!(
        out.stdout.contains("   baseline: green · exit 0 · abc1234"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn a_receipt_whose_halves_disagree_fails_verification() -> TestResult {
    let scratch = Scratch::new("acceptance-halves")?;
    let cases: [(&str, &str); 4] = [
        (
            "**Baseline:** red · exit 1 · abc1234 · 2026-12-09 10:00 · `cargo test`",
            "failed before the work",
        ),
        (
            "**Baseline:** skipped · no verify.md · 2026-12-09 10:00",
            "no half to compare",
        ),
        ("**Title:** x", "no **Baseline:** line"),
        (
            "**Baseline:** green · exit 0 · abc1234 · 2026-12-09 10:00 · `cargo build`",
            "another command",
        ),
    ];
    for (block, want) in cases {
        board(&scratch, &[block], Some("command: cargo test\n"))?;
        let out = scratch.run(&["acceptance", "x", "--project", "atlas"])?;
        assert_eq!(out.code, 5, "{block}: {}", out.stderr);
        assert!(out.stderr.contains(want), "{block}: {}", out.stderr);
        assert!(out.stdout.is_empty(), "{block}: {}", out.stdout);
    }
    board(
        &scratch,
        &["**Baseline:** waived · docs only · 2026-12-09 10:00"],
        Some("command: cargo test\n"),
    )?;
    let out = scratch.run(&["acceptance", "x", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    Ok(())
}

#[test]
fn a_ledger_medha_cannot_read_is_a_contract_error() -> TestResult {
    let scratch = Scratch::new("acceptance-contract")?;
    board(
        &scratch,
        &["**Baseline:** purple · exit 0 · abc1234"],
        Some("command: cargo test\n"),
    )?;
    let out = scratch.run(&["acceptance", "x", "--project", "atlas"])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(out.stderr.contains("medha did not write"), "{}", out.stderr);

    scratch.project(
        "atlas",
        &note(
            "atlas",
            "",
            &task(
                "owner::agent priority::high type::feature slug::x",
                &["**Title:** x"],
            ),
        ),
    )?;
    let out = scratch.run(&["acceptance", "x", "--project", "atlas"])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(out.stderr.contains("no status:: field"), "{}", out.stderr);
    Ok(())
}

#[test]
fn an_acceptance_the_project_does_not_declare_is_a_usage_error() -> TestResult {
    let scratch = Scratch::new("acceptance-usage")?;
    board(&scratch, &[GREEN], None)?;
    let out = scratch.run(&["acceptance", "x", "--project", "atlas"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("no "), "{}", out.stderr);

    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        "# command: nothing yet\n",
    )?;
    let out = scratch.run(&["acceptance", "x", "--project", "atlas"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr.contains("has no 'command:' line"),
        "{}",
        out.stderr
    );
    Ok(())
}

#[test]
fn a_checks_section_is_listed_one_line_per_check_with_json_too() -> TestResult {
    let scratch = Scratch::new("acceptance-checks")?;
    let section = "proposed-by: agent · 2026-12-09 10:00\n\n## Checks\n- id: fmt · kind: command · run: cargo fmt --all --check\n- id: guide · kind: file-exists · path: docs/guardrails.md\n";
    board(&scratch, &[], Some(section))?;
    let out = scratch.run(&["acceptance", "x", "--project", "atlas", "--json"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(json["command"], "");
    assert_eq!(json["checks"].as_array().map(Vec::len), Some(2));
    assert_eq!(json["checks"][0]["id"], "fmt");
    assert_eq!(json["checks"][0]["run"], "cargo fmt --all --check");
    assert_eq!(json["checks"][1]["kind"], "file-exists");

    let out = scratch.run(&["acceptance", "x", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("2 proposed check(s)"), "{}", out.stdout);
    assert!(
        out.stdout
            .contains("   - id: fmt · kind: command · run: cargo fmt --all --check\n"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout
            .contains("   - id: guide · kind: file-exists · path: docs/guardrails.md\n"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn a_task_that_is_not_there_is_an_operational_failure() -> TestResult {
    let scratch = Scratch::new("acceptance-missing")?;
    board(&scratch, &[GREEN], Some("command: cargo test\n"))?;
    let out = scratch.run(&["acceptance", "nope", "--project", "atlas"])?;
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert!(out.stderr.contains("task nope not found"), "{}", out.stderr);
    Ok(())
}
