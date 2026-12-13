use std::fs;

use crate::common::{Scratch, TestResult, note, read, task, taste};

const RUNNING: &str = "owner::agent status::in-progress priority::high type::feature slug::wire-it";
const BASELINE: &str = "**Baseline:** waived · docs only · 2026-12-09 09:00";
const PASSED: &str = "**Run:** started 2026-12-09 09:00 · outcome passed · sha:abc1234";
const FAILED: &str = "**Run:** started 2026-12-09 09:00 · outcome failed · sha:abc1234";
const RECEIPT: &str = "a receipt that says failed and nobody re-reads the diff";
const DELETE: &str = "a board of tasks nobody dares to delete";
const RELEASE: &str = "a release note for a feature nobody uses";

fn vision(day: &str) -> String {
    format!("- {day} · {RECEIPT}\n- {day} · {DELETE}\n- {day} · {RELEASE}\n")
}

fn write_vision(
    scratch: &Scratch,
    project: &str,
    body: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let notes = scratch.project_dir(project).join("notes");
    fs::create_dir_all(&notes)?;
    fs::write(notes.join("anti-vision.md"), body)?;
    Ok(())
}

fn running_board(scratch: &Scratch, run: &str) -> Result<(), Box<dyn std::error::Error>> {
    scratch.project(
        "atlas",
        &note(
            "atlas",
            "",
            &task(RUNNING, &["**Title:** Wire it", BASELINE, run]),
        ),
    )?;
    Ok(())
}

#[test]
fn init_writes_the_three_sentence_template_and_the_lint_asks_for_it() -> TestResult {
    let scratch = Scratch::new("vision-init")?;
    let dir = scratch.project_dir("demo");
    let out = scratch.run(&["init", &dir.display().to_string()])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let file = dir.join("notes").join("anti-vision.md");
    assert!(file.is_file(), "{}", out.stdout);
    assert!(
        out.stdout.contains("anti-vision:") && out.stdout.contains("a person writes them"),
        "{}",
        out.stdout
    );
    let text = read(&file)?;
    assert!(text.starts_with("# anti-vision\n"), "{text}");
    assert!(text.contains("- YYYY-MM-DD · "), "{text}");
    let lint = scratch.run(&["lint", &dir.join("project.md").display().to_string()])?;
    assert_eq!(lint.code, 0, "{}", lint.stdout);
    assert!(
        lint.stdout.contains("anti-vision.md has no dated sentence"),
        "{}",
        lint.stdout
    );
    Ok(())
}

#[test]
fn a_project_without_the_file_is_allowed_and_lints_a_warning() -> TestResult {
    let scratch = Scratch::new("vision-absent")?;
    fs::create_dir_all(scratch.project_dir("atlas").join("notes"))?;
    let file = scratch.project(
        "atlas",
        &note(
            "atlas",
            "",
            &task(
                "owner::me status::backlog priority::low type::chore slug::one",
                &["**Title:** One"],
            ),
        ),
    )?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(
        out.stdout
            .contains("project has no notes/anti-vision.md (three dated sentences"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.ends_with("ok: 2 warning(s), 0 error(s)\n"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn three_dated_sentences_are_silent_and_a_slogan_is_not() -> TestResult {
    let scratch = Scratch::new("vision-shape")?;
    let file = scratch.project(
        "atlas",
        &note(
            "atlas",
            "",
            &task(
                "owner::me status::backlog priority::low type::chore slug::one",
                &["**Title:** One"],
            ),
        ),
    )?;
    write_vision(&scratch, "atlas", &vision("2026-12-01"))?;
    taste(&scratch.project_dir("atlas"))?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!((out.code, out.stdout.as_str()), (0, ""), "{}", out.stderr);

    let thin = "- 2026-12-01 · sloppy\n";
    write_vision(&scratch, "atlas", thin)?;
    let out = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(
        out.stdout.contains("has 1 sentence(s); three is the shape"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout
            .contains(":1: warning: anti-vision.md: \"sloppy\" is a slogan"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn the_review_prints_the_sentences_before_the_verdict() -> TestResult {
    let scratch = Scratch::new("vision-review")?;
    running_board(&scratch, PASSED)?;
    write_vision(&scratch, "atlas", &vision("2026-12-01"))?;
    taste(&scratch.project_dir("atlas"))?;
    let out = scratch.run(&["review", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        format!(
            "anti-vision: {RECEIPT}\nanti-vision: {DELETE}\nanti-vision: {RELEASE}\ntaste: one sentence a reviewer holds a diff against\nwire-it: review\n"
        )
    );
    Ok(())
}

#[test]
fn a_refused_review_quotes_the_sentence_that_names_its_reason() -> TestResult {
    let scratch = Scratch::new("vision-refusal")?;
    running_board(&scratch, FAILED)?;
    write_vision(&scratch, "atlas", &vision("2026-12-01"))?;
    let out = scratch.run(&["review", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 6, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("refusing to review 'wire-it': the receipt says 'failed'"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains(&format!("anti-vision: {RECEIPT}\n")),
        "{}",
        out.stderr
    );
    Ok(())
}

#[test]
fn the_weekly_lists_the_projects_whose_anti_vision_was_touched() -> TestResult {
    let scratch = Scratch::new("vision-weekly")?;
    scratch.project("atlas", &note("atlas", "", ""))?;
    scratch.project("borealis", &note("borealis", "", ""))?;
    write_vision(&scratch, "atlas", &vision("2026-12-08"))?;
    write_vision(&scratch, "borealis", &vision("2026-11-20"))?;
    let out = scratch.run(&["queue", "--weekly"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.contains("anti-vision touched this week:\n"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout
            .contains(&format!("atlas · 2026-12-08 · {RECEIPT}\n")),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("borealis"), "{}", out.stdout);
    assert!(!out.stdout.contains("2026-11-20"), "{}", out.stdout);
    Ok(())
}
