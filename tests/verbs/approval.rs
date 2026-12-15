use std::fs;
use std::path::PathBuf;

use crate::common::{Scratch, TestResult, note, notes, read, task};

const BACKLOG: &str = "owner::agent status::backlog priority::high type::feature slug::wire-it";
const RUNNING: &str = "owner::agent status::in-progress priority::high type::feature slug::wire-it";

fn hash(command: &str, source: &str) -> String {
    medha::lock::sha256_hex(format!("{command}\n{source}").as_bytes())
}

fn approved(command: &str, source: &str) -> String {
    format!(
        "command: {command}\nsource: {source}\napproved-by: me · 2026-12-09 10:00 · tty\napproved-sha256: {}\n",
        hash(command, source)
    )
}

fn board(
    scratch: &Scratch,
    fields: &str,
    verify_md: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let file = scratch.project(
        "atlas",
        &note("atlas", "", &task(fields, &["**Title:** Wire it"])),
    )?;
    fs::write(scratch.project_dir("atlas").join("verify.md"), verify_md)?;
    Ok(file)
}

#[test]
fn approving_needs_a_terminal_and_writes_nothing_without_one() -> TestResult {
    let scratch = Scratch::new("approval-tty")?;
    board(&scratch, RUNNING, "command: true\n")?;
    let verify_md = scratch.project_dir("atlas").join("verify.md");
    let out = scratch.run(&["acceptance", "atlas", "--approve"])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    assert!(out.stderr.contains("terminal"), "{}", out.stderr);
    let out = scratch.run(&["acceptance", "atlas", "--approve", "--command", "make it"])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    assert_eq!(read(&verify_md)?, "command: true\n");
    Ok(())
}

#[test]
fn a_command_edited_after_its_approval_is_not_run() -> TestResult {
    let scratch = Scratch::new("approval-edit")?;
    board(
        &scratch,
        RUNNING,
        &format!("written-by: me\n{}", approved("true", "person")),
    )?;
    let verify_md = scratch.project_dir("atlas").join("verify.md");
    let out = scratch.run(&["verify", "wire-it", "--project", "atlas", "--dry-run"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let edited = read(&verify_md)?.replace("command: true", "command: false");
    fs::write(&verify_md, &edited)?;
    let out = scratch.run(&["verify", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("the command changed after it was approved"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&verify_md)?, edited);
    let resourced = edited
        .replace("command: false", "command: true")
        .replace("source: person", "source: cargo");
    fs::write(&verify_md, resourced)?;
    let out = scratch.run(&["verify", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    Ok(())
}

#[test]
fn a_changed_approval_skips_the_baseline_instead_of_running_it() -> TestResult {
    let scratch = Scratch::new("approval-baseline")?;
    let verify_md = approved("true", "person").replace("command: true", "command: touch ran.txt");
    let file = board(
        &scratch,
        "owner::agent status::backlog priority::high type::feature slug::wire-it",
        &verify_md,
    )?;
    let out = scratch.run(&["start", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        read(&file)?.contains(
            "**Baseline:** skipped · approval does not match the command · 2026-12-09 10:00"
        ),
        "{}",
        read(&file)?
    );
    assert!(!scratch.project_dir("atlas").join("ran.txt").exists());
    Ok(())
}

#[test]
fn a_project_with_no_command_says_how_to_get_one() -> TestResult {
    let scratch = Scratch::new("approval-none")?;
    let file = board(
        &scratch,
        "owner::agent status::backlog priority::high type::feature slug::wire-it",
        "# command: later\n",
    )?;
    let out = scratch.run(&["verify", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr.contains("medha acceptance atlas --propose"),
        "{}",
        out.stderr
    );
    fs::remove_file(scratch.project_dir("atlas").join("verify.md"))?;
    let out = scratch.run(&["verify", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr.contains("medha acceptance atlas --propose"),
        "{}",
        out.stderr
    );
    let out = scratch.run(&["start", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        read(&file)?.contains("**Baseline:** skipped · no acceptance command · 2026-12-09 10:00"),
        "{}",
        read(&file)?
    );
    Ok(())
}

#[test]
fn a_task_command_adds_to_the_project_command_and_never_replaces_it() -> TestResult {
    let scratch = Scratch::new("approval-task-command")?;
    let cases = [
        ("true", "verify::true", 0),
        ("true", "verify::false", 5),
        ("false", "verify::true", 5),
    ];
    for (project, extra, code) in cases {
        board(
            &scratch,
            &format!("{RUNNING} {extra}"),
            &format!("written-by: me\ncommand: {project}\n"),
        )?;
        let out = scratch.run(&["verify", "wire-it", "--project", "atlas"])?;
        assert_eq!(out.code, code, "{project} {extra}: {}", out.stderr);
        let text = read(&scratch.project_dir("atlas").join("verify.md"))?;
        let want = extra.trim_start_matches("verify::");
        assert!(
            text.contains(&format!("`({project}) && ({want})`")),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn a_declaration_is_a_legacy_approval_and_a_hash_is_not() -> TestResult {
    let scratch = Scratch::new("approval-lint")?;
    let file = board(&scratch, BACKLOG, "written-by: me\ncommand: true\n")?;
    notes(&scratch.project_dir("atlas"))?;
    let path = file.display().to_string();
    let out = scratch.run(&["lint", &path])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("legacy-approval"), "{}", out.stdout);
    assert!(
        out.stdout.contains("medha acceptance atlas --approve"),
        "{}",
        out.stdout
    );
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        approved("true", "person"),
    )?;
    let out = scratch.run(&["lint", &path])?;
    assert_eq!((out.code, out.stdout.as_str()), (0, ""), "{}", out.stderr);
    Ok(())
}

#[test]
fn an_unapproved_or_proposed_command_is_linted_with_the_command_that_fixes_it() -> TestResult {
    let scratch = Scratch::new("approval-lint-unapproved")?;
    let file = board(&scratch, BACKLOG, "command: true\n")?;
    notes(&scratch.project_dir("atlas"))?;
    let path = file.display().to_string();
    let verify_md = scratch.project_dir("atlas").join("verify.md");
    for text in [
        "command: true\n",
        "written-by: agent\ncommand: true\n",
        "command: true\nsource: person\nproposed-by: agent · 2026-12-09 10:00\n",
    ] {
        fs::write(&verify_md, text)?;
        let out = scratch.run(&["lint", &path])?;
        assert_eq!(out.code, 0, "{text}: {}{}", out.stdout, out.stderr);
        assert!(
            out.stdout.contains("unapproved-command"),
            "{text}: {}",
            out.stdout
        );
        assert!(
            out.stdout.contains("medha acceptance atlas --approve"),
            "{text}: {}",
            out.stdout
        );
    }
    fs::write(
        &verify_md,
        "written-by: agent\ntrusted: true\ncommand: true\n",
    )?;
    let out = scratch.run(&["lint", &path])?;
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(out.stdout.contains("legacy-approval"), "{}", out.stdout);
    Ok(())
}

#[test]
fn a_skipped_baseline_is_a_tool_failure_and_not_a_decision() -> TestResult {
    let scratch = Scratch::new("approval-skipped-baseline")?;
    let skipped = "**Baseline:** skipped · repo not found · 2026-12-09 09:00";
    let run = "**Run:** started 2026-12-09 09:00 · outcome passed · sha:abc1234";
    let tasks = task(RUNNING, &["**Title:** Wire it", skipped, run]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let before = fs::read(&file)?;
    let out = scratch.run(&["review", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 5, "{}", out.stderr);
    assert!(
        out.stderr.contains("baseline was skipped (repo not found)"),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn a_task_command_cannot_break_out_of_the_project_command() -> TestResult {
    let scratch = Scratch::new("approval-task-injection")?;
    for extra in ["x)||true", "x);true", "x;true", "$(true)", "a|b"] {
        let file = board(
            &scratch,
            &format!("{RUNNING} verify::{extra}"),
            "written-by: me\ncommand: false\n",
        )?;
        let before = fs::read(&file)?;
        let out = scratch.run(&["verify", "wire-it", "--project", "atlas"])?;
        assert_eq!(out.code, 2, "{extra}: {}", out.stderr);
        assert!(
            out.stderr.contains("verify:: must be one word"),
            "{}",
            out.stderr
        );
        assert_eq!(fs::read(&file)?, before);
    }
    Ok(())
}
