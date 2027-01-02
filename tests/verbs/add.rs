use std::fs;

use serde_json::Value;

use crate::common::{Scratch, TestResult, note, notes, read, task};

mod checks;

const EXISTING: &str = "owner::me status::backlog priority::low type::chore slug::old";

fn board(scratch: &Scratch) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    notes(&scratch.project_dir("atlas"))?;
    scratch.project(
        "atlas",
        &note("atlas", "", &task(EXISTING, &["**Title:** Old"])),
    )
}

#[test]
fn adds_a_backlog_task_that_lints_and_is_logged() -> TestResult {
    let scratch = Scratch::new("add-basic")?;
    let file = board(&scratch)?;
    let out = scratch.run(&["add", "Fix the <branch-name> login", "--project", "atlas"])?;
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (0, "fix-the-branch-name-login\n"),
        "{}",
        out.stderr
    );
    let text = read(&file)?;
    assert!(text.contains(
        "- [ ] #task owner::agent status::backlog priority::medium type::chore slug::fix-the-branch-name-login\n  **Title:** Fix the `<branch-name>` login\n"
    ), "{text}");
    let lint = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!((lint.code, lint.stdout.as_str()), (0, ""));
    let log = read(&scratch.project_dir("atlas").join("logs").join("2026-12.md"))?;
    assert!(
        log.contains("· created · fix-the-branch-name-login · agent/chore"),
        "{log}"
    );
    Ok(())
}

#[test]
fn every_option_lands_on_the_task() -> TestResult {
    let scratch = Scratch::new("add-options")?;
    let file = board(&scratch)?;
    let out = scratch.run(&[
        "add",
        "--json",
        "Ship it",
        "--project",
        "atlas",
        "--slug",
        "ship-it",
        "--owner",
        "me",
        "--priority",
        "high",
        "--type",
        "feature",
        "--description",
        "Why  it\nmatters",
        "--acceptance",
        "1. `bash tests/run.sh` exits 0.",
        "--blocked-by",
        "old,external:legal",
        "--milestone",
        "m1",
        "--budget",
        "80k,3a",
        "--touch",
        "src/**,docs/*.md",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(
        (json["created"].clone(), json["slug"].clone()),
        (true.into(), "ship-it".into())
    );
    assert_eq!(json["status"], "backlog");
    let text = read(&file)?;
    assert!(text.contains(
        "- [ ] #task owner::me status::backlog priority::high type::feature slug::ship-it blocked_by::old,external:legal milestone::m1 budget::80k,3a touch::src/**,docs/*.md\n  **Title:** Ship it\n  **Description:** Why it matters\n  **Acceptance:** 1. `bash tests/run.sh` exits 0.\n"
    ), "{text}");
    assert_eq!(scratch.run(&["lint", &file.display().to_string()])?.code, 0);
    Ok(())
}

#[test]
fn goal_and_verify_are_independent_task_fields() -> TestResult {
    let scratch = Scratch::new("add-goal")?;
    let file = board(&scratch)?;
    for (slug, flags, expected) in [
        ("goal", &["--goal"][..], "mode::goal"),
        ("check", &["--verify", "./test.sh"], "verify::./test.sh"),
        (
            "both",
            &["--goal", "--verify", "./test.sh"],
            "mode::goal verify::./test.sh",
        ),
    ] {
        let mut args = vec!["add", slug, "--project", "atlas"];
        args.extend_from_slice(flags);
        let out = scratch.run(&args)?;
        assert_eq!(out.code, 0, "{}", out.stderr);
        let text = read(&file)?;
        assert!(
            text.contains(&format!("slug::{slug} {expected}\n")),
            "{text}"
        );
    }
    assert_eq!(scratch.run(&["lint", &file.display().to_string()])?.code, 0);
    Ok(())
}

#[test]
fn a_crlf_bom_board_keeps_its_bytes() -> TestResult {
    let scratch = Scratch::new("add-crlf")?;
    let text = format!(
        "\u{feff}{}",
        note("atlas", "", &task(EXISTING, &["**Title:** Old"])).replace('\n', "\r\n")
    );
    let file = scratch.project("atlas", &text)?;
    assert_eq!(
        scratch.run(&["add", "New one", "--project", "atlas"])?.code,
        0
    );
    let after = fs::read_to_string(&file)?;
    assert!(
        after.starts_with(&text.trim_end_matches("\r\n").to_owned()),
        "{after:?}"
    );
    assert!(
        after.contains("slug::new-one\r\n  **Title:** New one"),
        "{after:?}"
    );
    assert!(
        !after.replace("\r\n", "").contains('\n'),
        "a bare LF crept in: {after:?}"
    );
    Ok(())
}

#[test]
fn a_note_without_a_tasks_section_gets_one() -> TestResult {
    let scratch = Scratch::new("add-no-section")?;
    let file = scratch.project(
        "atlas",
        "---\nproject: atlas\nstatus: active\n---\n# atlas\n",
    )?;
    assert_eq!(
        scratch.run(&["add", "First", "--project", "atlas"])?.code,
        0
    );
    assert!(
        read(&file)?.contains("# atlas\n\n## Tasks\n\n- [ ] #task owner::agent"),
        "{}",
        read(&file)?
    );
    Ok(())
}

#[test]
fn a_taken_slug_is_refused_unless_it_is_the_same_task() -> TestResult {
    let scratch = Scratch::new("add-duplicate")?;
    let file = board(&scratch)?;
    let first = scratch.run(&["add", "Same", "--project", "atlas", "--slug", "same"])?;
    assert_eq!(first.code, 0);
    let before = fs::read(&file)?;

    let again = scratch.run(&["add", "Same", "--project", "atlas", "--slug", "same"])?;
    assert_eq!(again.code, 2);
    assert!(
        again
            .stderr
            .contains("slug 'same' already exists in project 'atlas'"),
        "{}",
        again.stderr
    );

    let noop = scratch.run(&[
        "add",
        "Same",
        "--project",
        "atlas",
        "--slug",
        "same",
        "--if-absent",
        "--json",
    ])?;
    assert_eq!(noop.code, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&noop.stdout)?["created"],
        false
    );
    assert_eq!(fs::read(&file)?, before);

    let other = scratch.run(&[
        "add",
        "Different",
        "--project",
        "atlas",
        "--slug",
        "same",
        "--if-absent",
    ])?;
    assert_eq!(other.code, 2);
    let log = read(&scratch.project_dir("atlas").join("logs").join("2026-12.md"))?;
    assert_eq!(log.matches("created · same").count(), 1, "{log}");
    Ok(())
}

#[test]
fn bad_input_is_refused_before_anything_is_written() -> TestResult {
    let scratch = Scratch::new("add-invalid")?;
    let file = board(&scratch)?;
    let before = fs::read(&file)?;
    let cases: [(&[&str], i32); 13] = [
        (&["add", "x", "--project", "atlas", "--verify", ""], 2),
        (&["add", "x", "--project", "atlas", "--verify", "a b"], 2),
        (&["add", "x", "--project", "atlas", "--verify", "a;b"], 2),
        (&["add", "  ", "--project", "atlas"], 2),
        (
            &["add", "x", "--project", "atlas", "--slug", "Not_Kebab"],
            2,
        ),
        (&["add", "!!!", "--project", "atlas"], 2),
        (&["add", "x", "--project", "atlas", "--owner", "robot"], 2),
        (&["add", "x", "--project", "atlas", "--milestone", "M 1"], 2),
        (
            &["add", "x", "--project", "atlas", "--blocked-by", "ok,,bad"],
            2,
        ),
        (
            &["add", "x", "--project", "atlas", "--touch", "src/**, docs"],
            2,
        ),
        (&["add", "x", "--project", "atlas", "--budget", "0a"], 4),
        (&["add", "x", "--project", "nowhere"], 2),
        (&["add", "x"], 2),
    ];
    for (args, code) in cases {
        let out = scratch.run(args)?;
        assert_eq!(out.code, code, "{args:?}: {}", out.stderr);
    }
    assert_eq!(fs::read(&file)?, before);
    assert!(!scratch.project_dir("atlas").join("logs").exists());
    Ok(())
}
