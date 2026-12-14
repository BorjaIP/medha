use crate::common::{Scratch, TestResult, note, read, task};

const FIELDS: &str = "owner::agent status::backlog priority::high type::feature slug::wire-it";

fn runs(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim_start)
        .filter(|line| line.starts_with("**Run:**"))
        .collect()
}

fn start(scratch: &Scratch, body: &str) -> TestResult {
    let address = format!("repo /r · branch main · {body}");
    let out = scratch.run(&["start", "wire-it", "--project", "atlas", "--run", &address])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    Ok(())
}

#[test]
fn a_claim_taken_after_a_block_opens_a_new_run() -> TestResult {
    let scratch = Scratch::new("start-reclaim-blocked")?;
    let tasks = task(FIELDS, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    start(&scratch, "first claim")?;
    let out = scratch.run(&[
        "block",
        "wire-it",
        "--project",
        "atlas",
        "--reason",
        "stuck",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    start(&scratch, "second claim")?;
    let text = read(&file)?;
    let found = runs(&text);
    assert_eq!(found.len(), 2, "{text}");
    assert!(found[0].contains("first claim"), "{text}");
    assert!(found[1].contains("second claim"), "{text}");
    Ok(())
}

#[test]
fn a_claim_taken_after_a_closed_run_opens_a_new_run() -> TestResult {
    let scratch = Scratch::new("start-reclaim-closed")?;
    let closed = "**Run:** started 2026-12-01 09:00 · ended 2026-12-01 10:00 · released";
    let tasks = task(FIELDS, &["**Title:** Wire it", closed]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    start(&scratch, "again")?;
    let text = read(&file)?;
    let found = runs(&text);
    assert_eq!(found.len(), 2, "{text}");
    assert!(found[0].ends_with("released"), "{text}");
    assert!(found[1].contains("again"), "{text}");
    Ok(())
}

#[test]
fn a_resume_on_an_open_run_keeps_the_one_run() -> TestResult {
    let scratch = Scratch::new("start-reclaim-open")?;
    let tasks = task(FIELDS, &["**Title:** Wire it"]);
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    start(&scratch, "first claim")?;
    let out = scratch.run(&["start", "wire-it", "--project", "atlas", "--resume"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert_eq!(runs(&text).len(), 1, "{text}");
    Ok(())
}
