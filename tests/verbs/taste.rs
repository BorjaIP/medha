use std::fs;

use crate::common::{Scratch, TestResult, anti_vision, note, notes, read, task};

const RUNNING: &str = "owner::agent status::in-progress priority::high type::feature slug::wire-it";
const BASELINE: &str = "**Baseline:** waived · docs only · 2026-12-09 09:00";
const PASSED: &str = "**Run:** started 2026-12-09 09:00 · outcome passed · sha:abc1234";
const BAR: &str = "one sentence a reviewer holds a diff against";

const TEMPLATE: &str = "\
# taste

The five things this project wants, the five it never does, and the one sentence a reviewer holds a diff against.

want: write the first thing this project wants, in a sentence
want: write the second thing this project wants, in a sentence
want: write the third thing this project wants, in a sentence
want: write the fourth thing this project wants, in a sentence
want: write the fifth thing this project wants, in a sentence
never: write the first thing this project never does, in a sentence
never: write the second thing this project never does, in a sentence
never: write the third thing this project never does, in a sentence
never: write the fourth thing this project never does, in a sentence
never: write the fifth thing this project never does, in a sentence
bar: TODO
";

fn wants(n: usize) -> String {
    (1..=n)
        .map(|i| format!("want: the {i}th thing this project wants, in a sentence\n"))
        .collect()
}

fn nevers(n: usize) -> String {
    (1..=n)
        .map(|i| format!("never: the {i}th thing this project never does, in a sentence\n"))
        .collect()
}

fn body(want_lines: usize, never_lines: usize, bar: &str) -> String {
    format!("{}{}{bar}", wants(want_lines), nevers(never_lines))
}

fn running_board(scratch: &Scratch) -> Result<(), Box<dyn std::error::Error>> {
    scratch.project(
        "atlas",
        &note(
            "atlas",
            "",
            &task(RUNNING, &["**Title:** Wire it", BASELINE, PASSED]),
        ),
    )?;
    Ok(())
}

#[test]
fn init_writes_the_exact_template_and_pins_its_shape() -> TestResult {
    let scratch = Scratch::new("taste-init")?;
    let dir = scratch.project_dir("demo");
    let out = scratch.run(&["init", &dir.display().to_string()])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let file = dir.join("notes").join("taste.md");
    assert!(file.is_file(), "{}", out.stdout);
    assert!(
        out.stdout.contains("taste:") && out.stdout.contains("a person writes them"),
        "{}",
        out.stdout
    );
    let text = read(&file)?;
    assert_eq!(text, TEMPLATE);
    assert_eq!(text.matches("\nwant: ").count(), 5, "{text}");
    assert_eq!(text.matches("\nnever: ").count(), 5, "{text}");
    assert_eq!(text.matches("\nbar: ").count(), 1, "{text}");

    let lint = scratch.run(&["lint", &dir.join("project.md").display().to_string()])?;
    assert_eq!(lint.code, 0, "{}", lint.stdout);
    assert!(
        lint.stdout
            .contains("taste.md: bar: \"TODO\" is shorter than a sentence"),
        "{}",
        lint.stdout
    );
    Ok(())
}

#[test]
fn a_project_without_the_file_is_allowed_and_lints_a_warning() -> TestResult {
    let scratch = Scratch::new("taste-absent")?;
    anti_vision(&scratch.project_dir("atlas"))?;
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
            .contains("project has no notes/taste.md (five want: and five never:"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.ends_with("ok: 1 warning(s), 0 error(s)\n"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn five_of_each_under_one_sentence_is_silent_and_thin_lists_warn() -> TestResult {
    let scratch = Scratch::new("taste-shape")?;
    notes(&scratch.project_dir("atlas"))?;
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
    let path = file.display().to_string();
    let out = scratch.run(&["lint", &path])?;
    assert_eq!((out.code, out.stdout.as_str()), (0, ""), "{}", out.stderr);

    let taste = scratch.project_dir("atlas").join("notes/taste.md");
    fs::write(&taste, body(4, 5, &format!("bar: {BAR}\n")))?;
    let out = scratch.run(&["lint", &path])?;
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(
        out.stdout
            .contains("taste.md has 4 want: line(s); five is the shape"),
        "{}",
        out.stdout
    );

    fs::write(&taste, body(5, 4, &format!("bar: {BAR}\n")))?;
    let out = scratch.run(&["lint", &path])?;
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(
        out.stdout
            .contains("taste.md has 4 never: line(s); five is the shape"),
        "{}",
        out.stdout
    );

    fs::write(&taste, body(5, 5, ""))?;
    let out = scratch.run(&["lint", &path])?;
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(
        out.stdout
            .contains("taste.md has no bar: line; one sentence is the bar"),
        "{}",
        out.stdout
    );

    fs::write(&taste, body(5, 5, "bar: TODO\n"))?;
    let out = scratch.run(&["lint", &path])?;
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(
        out.stdout
            .contains(":11: warning: taste.md: bar: \"TODO\" is shorter than a sentence"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.ends_with("ok: 1 warning(s), 0 error(s)\n"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn the_review_prints_the_bar_before_the_verdict() -> TestResult {
    let scratch = Scratch::new("taste-review")?;
    running_board(&scratch)?;
    notes(&scratch.project_dir("atlas"))?;
    let out = scratch.run(&["review", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout
            .ends_with(&format!("taste: {BAR}\nwire-it: review\n")),
        "{}",
        out.stdout
    );
    assert!(out.stdout.starts_with("anti-vision: "), "{}", out.stdout);
    Ok(())
}

#[test]
fn a_project_without_a_taste_prints_none() -> TestResult {
    let scratch = Scratch::new("taste-review-none")?;
    running_board(&scratch)?;
    let out = scratch.run(&["review", "wire-it", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "taste: none\nwire-it: review\n");
    Ok(())
}
