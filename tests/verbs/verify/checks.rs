use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use crate::common::{Scratch, TestResult, read};

use super::{board, running, verify};

const ITEM: &str = "- id: one · kind: command · run: true";

fn section(scratch: &Scratch, body: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let file = board(scratch, "true", &running(&["**Title:** Wire it"]))?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        format!("written-by: me\n\n## Checks\n{body}"),
    )?;
    Ok(file)
}

fn log(scratch: &Scratch) -> Result<String, Box<dyn std::error::Error>> {
    read(
        &scratch
            .project_dir("atlas")
            .join(".verify")
            .join("wire-it.log"),
    )
}

fn rows(scratch: &Scratch) -> Result<Value, Box<dyn std::error::Error>> {
    let text = read(
        &scratch
            .project_dir("atlas")
            .join(".verify")
            .join("wire-it.json"),
    )?;
    Ok(serde_json::from_str(&text)?)
}

#[test]
fn a_three_check_section_runs_each_command_in_written_order() -> TestResult {
    let scratch = Scratch::new("verify-checks-pass")?;
    let file = section(
        &scratch,
        "- id: one · kind: command · run: echo one\n\
         - id: two · kind: command · run: echo two\n\
         - id: three · kind: command · run: true\n",
    )?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        log(&scratch)?,
        "--- check one ---\none\n--- check two ---\ntwo\n--- check three ---\n"
    );
    let text = read(&file)?;
    assert!(text.contains("· checks:3/3\n"), "{text}");
    let json = rows(&scratch)?;
    assert_eq!(json["checks"].as_array().map(Vec::len), Some(3), "{json}");
    assert_eq!(json["checks"][1]["id"], "two");
    assert_eq!(json["checks"][1]["result"], "passed");
    assert_eq!(json["checks"][1]["evidence"]["rc"], 0);
    assert!(
        json["checks"][1]["evidence"]["sha256"].is_string(),
        "{json}"
    );
    Ok(())
}

#[test]
fn a_failing_required_check_exits_5_and_records_the_tally() -> TestResult {
    let scratch = Scratch::new("verify-checks-required")?;
    let file = section(
        &scratch,
        "- id: one · kind: command · run: true\n\
         - id: two · kind: command · run: exit 4\n\
         - id: three · kind: command · run: true\n",
    )?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 5, "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains("outcome failed · sha:none · confidence 0 · checks:2/3"),
        "{text}"
    );
    let json = rows(&scratch)?;
    assert_eq!(json["checks"][1]["result"], "failed");
    assert_eq!(json["checks"][1]["evidence"]["rc"], 4);
    assert_eq!(json["checks"][2]["result"], "passed");
    Ok(())
}

#[test]
fn a_failing_optional_check_leaves_the_run_passed() -> TestResult {
    let scratch = Scratch::new("verify-checks-optional")?;
    let file = section(
        &scratch,
        "- id: one · kind: command · run: true\n\
         - id: two · kind: command · run: exit 4 · required: no\n",
    )?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(read(&file)?.contains("· checks:1/1"), "{file:?}");
    let json = rows(&scratch)?;
    assert_eq!(json["checks"][1]["required"], false);
    assert_eq!(json["checks"][1]["result"], "failed");
    Ok(())
}

#[test]
fn a_section_the_person_did_not_approve_is_refused() -> TestResult {
    let scratch = Scratch::new("verify-checks-unapproved")?;
    let file = board(&scratch, "true", &running(&["**Title:** Wire it"]))?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        format!("## Checks\n{ITEM}\n"),
    )?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    assert!(!scratch.project_dir("atlas").join(".verify").exists());
    assert!(read(&file)?.contains("**Title:** Wire it"));
    Ok(())
}

#[test]
fn an_approved_section_that_changed_afterwards_exits_18() -> TestResult {
    let scratch = Scratch::new("verify-checks-changed")?;
    let sum = medha::lock::sha256_hex("id: one · kind: command · run: true".as_bytes());
    let approved = format!(
        "written-by: me\napproved-by: me · 2026-12-09 10:00 · tty\napproved-sha256: {sum}\n\n\
         ## Checks\n{ITEM}\n"
    );
    let file = board(&scratch, "true", &running(&["**Title:** Wire it"]))?;
    let path = scratch.project_dir("atlas").join("verify.md");
    fs::write(&path, &approved)?;
    assert_eq!(verify(&scratch, &[])?.code, 0);
    fs::write(&path, approved.replace("run: true", "run: false"))?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    assert!(
        out.stderr.contains("changed after it was approved"),
        "{}",
        out.stderr
    );
    assert!(
        read(&file)?.contains("outcome passed"),
        "the pass was rewritten"
    );
    Ok(())
}

#[test]
fn a_frozen_checks_digest_that_no_longer_matches_exits_18() -> TestResult {
    let scratch = Scratch::new("verify-checks-drift")?;
    let item = "id: one · kind: command · run: true";
    let tasks = crate::common::task(
        "owner::agent status::in-progress priority::high type::feature slug::wire-it",
        &[
            "**Title:** Wire it",
            "**Baseline:** red · exit 1 · no-git · 2026-12-09 09:00 · `false` · checks:000000000000",
        ],
    );
    let file = scratch.project("atlas", &crate::common::note("atlas", "", &tasks))?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        format!("written-by: me\n\n## Checks\n- {item}\n"),
    )?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    assert!(out.stderr.contains("--resume"), "{}", out.stderr);

    let frozen: String = medha::lock::sha256_hex(item.as_bytes())
        .chars()
        .take(12)
        .collect();
    let text = read(&file)?.replace("checks:000000000000", &format!("checks:{frozen}"));
    fs::write(&file, text)?;
    assert_eq!(verify(&scratch, &[])?.code, 0);
    Ok(())
}

#[test]
fn a_check_kind_that_is_not_run_yet_is_skipped_and_never_counted() -> TestResult {
    let scratch = Scratch::new("verify-checks-skipped")?;
    let file = section(
        &scratch,
        "- id: one · kind: command · run: true\n\
         - id: guide · kind: file-exists · path: docs/guardrails.md\n",
    )?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stderr.contains("check guide (file-exists): skipped"),
        "{}",
        out.stderr
    );
    let json = rows(&scratch)?;
    assert_eq!(json["checks"][1]["result"], "skipped");
    assert!(
        json["checks"][1]["evidence"]["reason"].is_string(),
        "{json}"
    );
    assert!(
        read(&file)?.contains("checks:1/1"),
        "a skipped check was counted"
    );
    Ok(())
}
