use std::fs;

use serde_json::Value;

use crate::common::{Scratch, TestResult, note, task};

const GOOD: &str = "owner::agent status::backlog priority::high type::chore slug::one";

fn lint(scratch: &Scratch, tasks: &str) -> Result<(i32, String), Box<dyn std::error::Error>> {
    let file = scratch.project("atlas", &note("atlas", "", tasks))?;
    fs::create_dir_all(scratch.project_dir("atlas").join("notes"))?;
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
fn a_dependency_cycle_names_both_tasks() -> TestResult {
    let scratch = Scratch::new("lint-cycle")?;
    let tasks = [
        task(
            "owner::me status::backlog priority::low type::chore slug::a blocked_by::b",
            &[],
        ),
        task(
            "owner::me status::backlog priority::low type::chore slug::b blocked_by::a",
            &[],
        ),
    ]
    .concat();
    let (code, out) = lint(&scratch, &tasks)?;
    assert_eq!(code, 1);
    assert!(
        out.contains("dependency cycle includes a") && out.contains("dependency cycle includes b"),
        "{out}"
    );
    Ok(())
}

#[test]
fn a_review_with_a_failed_last_run_fails_unless_a_retry_passed() -> TestResult {
    let scratch = Scratch::new("lint-outcome")?;
    let review = |runs: &[&str]| {
        let mut blocks = vec![
            "**Title:** x",
            "**Trace:** commit abc1234",
            "**Baseline:** waived · x · 2026-12-08 11:20",
        ];
        blocks.extend(runs);
        task(
            "owner::agent status::review priority::low type::fix slug::a",
            &blocks,
        )
    };
    let (code, out) = lint(&scratch, &review(&["**Run:** started x · outcome failed"]))?;
    assert!(
        code == 1 && out.contains("is in review with a failed outcome"),
        "{out}"
    );
    let retried = review(&[
        "**Run:** started x · outcome failed",
        "**Run:** started y · outcome passed",
    ]);
    let (code, out) = lint(&scratch, &retried)?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("2 runs and no **Rejected:** line"), "{out}");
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
fn the_frontmatter_is_checked() -> TestResult {
    let scratch = Scratch::new("lint-frontmatter")?;
    let file = scratch.project("atlas", "---\nproject: atlas\nstatus: sleeping\n---\n")?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(out.code, 1);
    assert!(
        out.stdout.contains(
            ":3: error: invalid project status \"sleeping\" (active|paused|done|archived)"
        ),
        "{}",
        out.stdout
    );
    let file = scratch.project("atlas", "---\nproject: atlas\n")?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert!(
        out.stdout.contains(":2: error: frontmatter is not closed"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn a_project_without_notes_is_warned_about() -> TestResult {
    let scratch = Scratch::new("lint-notes")?;
    let file = scratch.project(
        "atlas",
        &note("atlas", "", &task(GOOD, &["**Title:** One"])),
    )?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(out.code, 0);
    assert!(
        out.stdout
            .contains("project.md:0: warning: project folder has no notes/"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn a_kpi_needs_a_blind_spot_of_six_words() -> TestResult {
    let scratch = Scratch::new("lint-loop")?;
    let tasks = task(GOOD, &["**Title:** One"]);
    let loop_md = scratch.project_dir("atlas").join("loop.md");
    for (text, line, want) in [
        (
            "---\nproject: atlas\nkpi: \"bash k.sh --direction up\"\n---\n\n# Loop\n",
            3,
            "kpi bash k.sh has no blind:: line",
        ),
        (
            "---\nproject: atlas\nkpi: \"bash k.sh --direction up\"\n---\n\n- blind:: none\n",
            6,
            "declares a blind:: of 1 words",
        ),
        (
            "---\nproject: atlas\n---\n\n- blind:: it hides how long the suite takes overall\n",
            1,
            "no kpi: in the frontmatter",
        ),
    ] {
        lint(&scratch, &tasks)?;
        fs::write(&loop_md, text)?;
        let (code, out) = lint(&scratch, &tasks)?;
        assert!(
            code == 1 && out.contains(&format!("loop.md:{line}: error: ")) && out.contains(want),
            "{out}"
        );
    }
    fs::write(
        &loop_md,
        "---\nproject: atlas\nkpi: \"bash k.sh --direction up\"\n---\n\n\
         - blind:: it hides how long the suite takes overall\n",
    )?;
    assert_eq!(lint(&scratch, &tasks)?, (0, String::new()));
    Ok(())
}

#[test]
fn a_skill_is_linted_for_its_trigger_only() -> TestResult {
    let scratch = Scratch::new("lint-skill")?;
    let skill = scratch.root.join("SKILL.md");
    for (text, code, want) in [
        (
            "---\nname: a\ndescription: Does things.\n---\n",
            0,
            "3: warning: description has no trigger",
        ),
        (
            "---\nname: a\ndescription: >\n  Use when the user says \"go\".\n---\n",
            0,
            "",
        ),
        ("no frontmatter\n", 0, "1: warning: missing frontmatter"),
        (
            "---\nname: a\n---\n",
            0,
            "warning: frontmatter missing \"description\"",
        ),
        ("---\nname: a\n", 0, "warning: frontmatter is not closed"),
    ] {
        fs::write(&skill, text)?;
        let out = scratch.run(&["lint", &skill.display().to_string()])?;
        assert_eq!(out.code, code, "{text:?}: {}", out.stdout);
        assert!(out.stdout.contains(want), "{text:?}: {}", out.stdout);
    }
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
fn a_trace_into_a_transcript_file_is_named() -> TestResult {
    let scratch = Scratch::new("lint-sessions")?;
    let (code, out) = lint(
        &scratch,
        &task(
            "owner::agent status::backlog priority::high type::chore slug::a",
            &["**Title:** A", "**Trace:** sessions/2026-12-07.md"],
        ),
    )?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("traces to a session transcript"), "{out}");
    Ok(())
}

#[test]
fn a_malformed_outcome_word_is_not_a_receipt() -> TestResult {
    let scratch = Scratch::new("lint-outcome-word")?;
    let tasks = concat!(
        "- [ ] #task owner::agent status::review priority::high type::chore slug::a\n",
        "  **Title:** A\n",
        "  **Trace:** commit abc1234\n",
        "  **Baseline:** waived · x · 2026-12-08 11:20\n",
        "  **Run:** outcome failed2\n\n",
        "- [ ] #task owner::agent status::backlog priority::high type::chore slug::b blocked_by::a\n",
        "  **Title:** B\n",
    );
    let (code, out) = lint(&scratch, tasks)?;
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("a is in review with no outcome"), "{out}");
    assert!(!out.contains("failed outcome"), "{out}");
    Ok(())
}

#[test]
fn a_worktree_line_is_not_a_warning() -> TestResult {
    let scratch = Scratch::new("lint-worktree")?;
    let tasks = task(
        "owner::me status::in-progress priority::high type::chore slug::one",
        &[
            "**Title:** One",
            "**Run:** started 2026-12-09 09:00",
            "**Worktree:** /home/u/trees/one",
        ],
    );
    let (code, out) = lint(&scratch, &tasks)?;
    assert_eq!((code, out.as_str()), (0, ""), "{out}");
    Ok(())
}

#[test]
fn a_run_nobody_closed_is_stale_at_twelve_hours() -> TestResult {
    let scratch = Scratch::new("lint-stale-run")?;
    let stale = task(
        "owner::me status::in-progress priority::high type::chore slug::old",
        &["**Title:** Old", "**Run:** started 2026-12-08 21:00"],
    );
    let (code, out) = lint(&scratch, &stale)?;
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("warning: stale since 2026-12-08 21:00 with no outcome"),
        "{out}"
    );

    for (slug, run) in [
        ("eleven", "started 2026-12-08 23:00"),
        ("ended", "started 2026-12-08 20:00 · ended 2026-12-08 21:30"),
    ] {
        let fields =
            format!("owner::me status::in-progress priority::high type::chore slug::{slug}");
        let line = format!("**Run:** {run}");
        let (code, out) = lint(&scratch, &task(&fields, &["**Title:** x", line.as_str()]))?;
        assert_eq!((code, out.as_str()), (0, ""), "{out}");
    }
    Ok(())
}
