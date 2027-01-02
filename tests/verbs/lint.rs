use std::fs;

use serde_json::Value;

use crate::common::{Scratch, TestResult, note, notes, task};

mod dependencies;
mod frontmatter;
mod receipt_audit;
mod receipts;

const GOOD: &str = "owner::agent status::backlog priority::high type::chore slug::one";

fn lint(scratch: &Scratch, tasks: &str) -> Result<(i32, String), Box<dyn std::error::Error>> {
    let file = scratch.project("atlas", &note("atlas", "", tasks))?;
    notes(&scratch.project_dir("atlas"))?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    Ok((out.code, out.stdout))
}

#[test]
fn a_clean_board_is_silent() -> TestResult {
    let scratch = Scratch::new("lint-clean")?;
    let (code, out) = lint(&scratch, &task(GOOD, &["**Title:** One"]))?;
    assert_eq!((code, out.as_str()), (0, ""));
    Ok(())
}
#[test]
fn a_field_with_no_task_above_it_is_reported() -> TestResult {
    let scratch = Scratch::new("lint-orphan")?;
    let file = scratch.project("atlas", "  **Trace:** #147\n")?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(out.code, 1);
    let want = ":1: error: indented **Trace:** sits outside any task\n";
    assert!(out.stdout.contains(want), "{}", out.stdout);
    Ok(())
}
#[test]
fn every_error_names_its_line_and_fails() -> TestResult {
    let scratch = Scratch::new("lint-errors")?;
    let cases = [
        (
            "owner::robot status::backlog priority::high type::chore slug::a",
            "invalid owner \"robot\" (me|agent)",
        ),
        (
            "owner::me status::planning priority::high type::chore slug::a",
            "retired state \"planning\"",
        ),
        (
            "owner::me status::backlog priority::high type::chore",
            "missing field \"slug\"",
        ),
        (
            "owner::me status::backlog priority::high type::chore slug::Bad_Slug",
            "not kebab-case",
        ),
        (
            "owner::me status::in-progress priority::high type::chore slug::a",
            "status in-progress requires **Run:**",
        ),
        (
            "owner::agent status::done priority::high type::chore slug::a",
            "status done requires **Trace:**",
        ),
        (
            "owner::me status::backlog priority::high type::chore slug::a budget::0a",
            "budget:: \"0a\" is out of range",
        ),
        (
            "owner::me status::backlog priority::high type::chore slug::a turns::twelve",
            "turns:: cannot read \"twelve\"",
        ),
        (
            "owner::me status::backlog priority::high type::chore slug::a maxturn::1m,2h",
            "maxturn:: cannot read \"1m,2h\"",
        ),
        (
            "owner::me status::backlog priority::high type::chore slug::a blocked_by::a",
            "task a is blocked_by itself",
        ),
        (
            "owner::me status::backlog priority::high type::chore slug::a blocked_by::ghost",
            "a is blocked_by ghost, which is not a task",
        ),
    ];
    for (fields, want) in cases {
        let (code, out) = lint(&scratch, &task(fields, &["**Title:** x"]))?;
        assert_eq!(code, 1, "{fields}: {out}");
        assert!(out.contains(want), "{fields}: {out}");
    }
    let (code, out) = lint(
        &scratch,
        &task("owner::me status::backlog priority::high type::chore", &[]),
    )?;
    assert!(
        code == 1 && out.contains(":9: error: missing field"),
        "{out}"
    );
    assert!(out.ends_with("not ok: 0 warning(s), 1 error(s)\n"), "{out}");
    Ok(())
}
#[test]
fn warnings_never_change_the_exit_status() -> TestResult {
    let scratch = Scratch::new("lint-warnings")?;
    let long = format!("**Description:** {}", "x".repeat(601));
    let tasks = task(GOOD, &["**Title:** One", &long]);
    let (code, out) = lint(&scratch, &tasks)?;
    assert_eq!(code, 0);
    assert!(
        out.contains(":11: warning: description is 601 chars (over 600)"),
        "{out}"
    );
    assert!(out.ends_with("ok: 1 warning(s), 0 error(s)\n"), "{out}");

    let transcript = task(
        "owner::agent status::done priority::low type::fix slug::a",
        &[
            "**Title:** x",
            "**Trace:** private/sessions/abc-1/transcript",
        ],
    );
    let (code, out) = lint(&scratch, &transcript.replace("[ ]", "[x]"))?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("a traces to a session transcript"), "{out}");
    assert!(out.contains("status done has no **Baseline:**"), "{out}");
    Ok(())
}
#[test]
fn a_bare_tag_fails_unless_backticked_or_fenced() -> TestResult {
    let scratch = Scratch::new("lint-tags")?;
    let (code, out) = lint(
        &scratch,
        &task(GOOD, &["**Title:** open <branch-name> now"]),
    )?;
    assert!(
        code == 1 && out.contains("bare <tag> outside backticks"),
        "{out}"
    );
    let (code, out) = lint(
        &scratch,
        &task(GOOD, &["**Title:** open `<branch-name>` now"]),
    )?;
    assert_eq!((code, out.as_str()), (0, ""));
    Ok(())
}
#[test]
fn json_lists_every_file_and_lint_leaves_bytes_alone() -> TestResult {
    let scratch = Scratch::new("lint-json")?;
    let crlf = note("atlas", "", &task(GOOD, &["**Title:** One"])).replace('\n', "\r\n");
    let file = scratch.root.join("crlf.md");
    let bad = scratch.root.join("bad.md");
    fs::write(&file, format!("\u{feff}{crlf}"))?;
    fs::write(&bad, "oops\n")?;
    let before = fs::read(&file)?;
    let out = scratch.run(&[
        "lint",
        "--json",
        &file.display().to_string(),
        &bad.display().to_string(),
    ])?;
    assert_eq!(out.code, 1);
    let json: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(json["ok"], false);
    assert_eq!(json["files"][0]["errors"].as_array().map(Vec::len), Some(0));
    assert_eq!(json["files"][1]["errors"][0]["line"], 1);
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}
#[test]
fn usage_and_unreadable_files() -> TestResult {
    let scratch = Scratch::new("lint-usage")?;
    scratch.project(
        "atlas",
        &note("atlas", "", &task(GOOD, &["**Title:** One"])),
    )?;
    assert_eq!(scratch.run(&["lint"])?.code, 2);
    assert_eq!(scratch.run(&["lint", "--all", "x.md"])?.code, 2);
    let all = scratch.run(&["lint", "--all"])?;
    assert_eq!(all.code, 0, "{}", all.stdout);
    let missing = scratch.run(&["lint", "nowhere.md"])?;
    assert_eq!(
        (missing.code, missing.stdout.as_str()),
        (
            1,
            "nowhere.md:0: error: cannot read file\nnot ok: 0 warning(s), 1 error(s)\n"
        )
    );
    Ok(())
}

#[test]
fn a_review_task_with_an_acceptance_and_no_check_warns() -> TestResult {
    let scratch = Scratch::new("lint-check-warn")?;
    let blocks = [
        "**Title:** One",
        "**Acceptance:** 1. `bash tests/run.sh` exits 0.",
        "**Baseline:** waived · docs only · 2026-12-09 09:00",
        "**Trace:** commit abc1234",
    ];
    let (code, out) = lint(
        &scratch,
        &task(
            "owner::agent status::review priority::high type::feature slug::one",
            &blocks,
        ),
    )?;
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("review task one has an **Acceptance:** and no **Check:** line"),
        "{out}"
    );
    assert!(
        out.contains("medha acceptance <project> one --check"),
        "{out}"
    );
    Ok(())
}

#[test]
fn a_review_task_with_a_check_is_silent() -> TestResult {
    let scratch = Scratch::new("lint-check-quiet")?;
    let blocks = [
        "**Title:** One",
        "**Acceptance:** 1. `bash tests/run.sh` exits 0.",
        "**Check:** id: suite · kind: command · run: bash tests/run.sh",
        "**Baseline:** waived · docs only · 2026-12-09 09:00",
        "**Trace:** commit abc1234",
    ];
    let (code, out) = lint(
        &scratch,
        &task(
            "owner::agent status::review priority::high type::feature slug::one",
            &blocks,
        ),
    )?;
    assert_eq!((code, out.as_str()), (0, ""));
    Ok(())
}

#[test]
fn a_backlog_task_with_no_check_is_not_warned_about() -> TestResult {
    let scratch = Scratch::new("lint-check-backlog")?;
    let (code, out) = lint(
        &scratch,
        &task(
            GOOD,
            &[
                "**Title:** One",
                "**Acceptance:** 1. `bash tests/run.sh` exits 0.",
            ],
        ),
    )?;
    assert_eq!((code, out.as_str()), (0, ""));
    Ok(())
}
