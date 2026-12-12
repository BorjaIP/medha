//! Which task a `track` call lands on: matched by slug or title, and the refusals.

use std::fs;

use super::{agent, board, track};
use crate::common::{Scratch, TestResult, read, task};

#[test]
fn an_open_task_is_matched_by_slug_or_by_title() -> TestResult {
    let scratch = Scratch::new("track-match")?;
    let tasks = [
        agent("status::backlog slug::wire-it", "Wire the thing, please"),
        agent("status::done slug::old-one", "Old one"),
    ]
    .concat();
    let file = board(&scratch, "", &tasks)?;
    let by_slug = track(&scratch, &["wire-it"])?;
    assert_eq!(by_slug.code, 0, "{}", by_slug.stderr);
    assert_eq!(
        by_slug.stdout,
        "tracking: wire-it (backlog -> in-progress)\ncreated: none\nnext: nothing ready\n"
    );
    assert_eq!(read(&file)?.matches("#task").count(), 2);

    let scratch = Scratch::new("track-match-title")?;
    let file = board(
        &scratch,
        "",
        &agent("status::backlog slug::wire-it", "Wire the thing, please"),
    )?;
    let by_title = track(&scratch, &["WIRE the  thing please"])?;
    assert!(
        by_title
            .stdout
            .starts_with("tracking: wire-it (backlog -> in-progress)\ncreated: none\n"),
        "{}",
        by_title.stdout
    );
    assert_eq!(read(&file)?.matches("#task").count(), 1);
    Ok(())
}

#[test]
fn tracking_what_is_already_running_changes_nothing() -> TestResult {
    let scratch = Scratch::new("track-idempotent")?;
    let busy = task(
        "owner::agent status::in-progress priority::low type::chore slug::busy",
        &["**Title:** Busy", "**Run:** started 2026-12-01 09:00"],
    );
    let file = board(&scratch, "", &busy)?;
    let before = fs::read(&file)?;
    let out = track(&scratch, &["busy"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout
            .starts_with("tracking: busy (in-progress -> in-progress)\ncreated: none\n"),
        "{}",
        out.stdout
    );
    assert_eq!(fs::read(&file)?, before);
    assert!(!scratch.project_dir("atlas").join("logs").exists());
    Ok(())
}

#[test]
fn a_blocked_task_is_refused_and_a_done_slug_is_not_recreated() -> TestResult {
    let scratch = Scratch::new("track-blocked")?;
    let tasks = [
        agent("status::backlog slug::waits blocked_by::ghost", "Waits"),
        agent(
            "status::backlog slug::world blocked_by::external:legal",
            "World",
        ),
        agent("status::done slug::finished", "Finished"),
    ]
    .concat();
    let file = board(&scratch, "", &tasks)?;
    let before = fs::read(&file)?;
    let waits = track(&scratch, &["waits"])?;
    assert_eq!(waits.code, 4);
    assert!(
        waits.stderr.contains("waiting on: ghost"),
        "{}",
        waits.stderr
    );
    let world = track(&scratch, &["world"])?;
    assert_eq!(world.code, 4);
    assert!(world.stderr.contains("external:legal"), "{}", world.stderr);
    assert_eq!(
        track(&scratch, &["Finished again", "--slug", "finished"])?.code,
        4
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}
