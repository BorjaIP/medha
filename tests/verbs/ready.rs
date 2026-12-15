use serde_json::Value;

use crate::common::{Scratch, TestResult, note, task};

fn agent(slug: &str, status: &str, priority: &str, extra: &str, blocks: &[&str]) -> String {
    task(
        &format!(
            "owner::agent status::{status} priority::{priority} type::chore slug::{slug} {extra}"
        ),
        blocks,
    )
}

fn slugs(stdout: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let rows: Value = serde_json::from_str(stdout)?;
    Ok(rows
        .as_array()
        .ok_or("array")?
        .iter()
        .filter_map(|r| r["slug"].as_str().map(str::to_owned))
        .collect())
}

fn ready_slugs(s: &Scratch) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let out = s.run(&["ready", "--json"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    slugs(&out.stdout)
}

#[test]
fn done_settles_a_blocker() -> TestResult {
    let s = Scratch::new("ready-done")?;
    let tasks = [
        agent("base", "done", "medium", "", &["**Title:** Base"]),
        agent(
            "next",
            "backlog",
            "medium",
            "blocked_by::base",
            &["**Title:** Next"],
        ),
    ]
    .concat();
    s.project("atlas", &note("atlas", "", &tasks))?;
    assert_eq!(ready_slugs(&s)?, ["next"]);
    Ok(())
}

#[test]
fn review_settles_a_blocker_only_with_a_passing_outcome() -> TestResult {
    let cases = [
        (
            "passed-run",
            "**Run:** started 2026-12-01 09:00 · outcome passed",
            true,
        ),
        ("passed-note", "**Note:** checked · outcome passed", true),
        (
            "failed",
            "**Run:** started 2026-12-01 09:00 · outcome failed",
            false,
        ),
        (
            "nothing",
            "**Run:** started 2026-12-01 09:00 · ended 2026-12-01 10:00",
            false,
        ),
        (
            "lookalike",
            "**Run:** started 2026-12-01 09:00 · outcome passedx",
            false,
        ),
    ];
    for (tag, run, expected) in cases {
        let s = Scratch::new(&format!("ready-review-{tag}"))?;
        let tasks = [
            agent("base", "review", "medium", "", &["**Title:** Base", run]),
            agent(
                "next",
                "backlog",
                "medium",
                "blocked_by::base",
                &["**Title:** Next"],
            ),
        ]
        .concat();
        s.project("atlas", &note("atlas", "", &tasks))?;
        assert_eq!(
            ready_slugs(&s)?.contains(&"next".to_owned()),
            expected,
            "{tag}"
        );
    }
    Ok(())
}

#[test]
fn an_unfinished_or_unknown_blocker_keeps_a_task_out() -> TestResult {
    let s = Scratch::new("ready-unmet")?;
    let tasks = [
        agent("wip", "in-progress", "medium", "", &["**Title:** Wip"]),
        agent(
            "waits",
            "backlog",
            "medium",
            "blocked_by::wip",
            &["**Title:** Waits"],
        ),
        agent(
            "ghost",
            "backlog",
            "medium",
            "blocked_by::nowhere",
            &["**Title:** Ghost"],
        ),
        agent("free", "backlog", "medium", "", &["**Title:** Free"]),
    ]
    .concat();
    s.project("atlas", &note("atlas", "", &tasks))?;
    assert_eq!(ready_slugs(&s)?, ["free"]);
    Ok(())
}

#[test]
fn an_external_blocker_is_never_ready() -> TestResult {
    let s = Scratch::new("ready-external")?;
    let tasks = [
        agent(
            "world",
            "backlog",
            "high",
            "blocked_by::external:pypi-publisher",
            &["**Title:** World"],
        ),
        agent("free", "backlog", "low", "", &["**Title:** Free"]),
    ]
    .concat();
    s.project("atlas", &note("atlas", "", &tasks))?;
    assert_eq!(ready_slugs(&s)?, ["free"]);
    Ok(())
}

#[test]
fn only_backlog_tasks_of_the_agent_are_ready() -> TestResult {
    let s = Scratch::new("ready-owner")?;
    let mine = task(
        "owner::me status::backlog priority::high type::chore slug::mine",
        &["**Title:** Mine"],
    );
    let tasks = [
        mine,
        agent(
            "started",
            "in-progress",
            "high",
            "",
            &["**Title:** Started"],
        ),
        agent("agents", "backlog", "low", "", &["**Title:** Agents"]),
    ]
    .concat();
    s.project("atlas", &note("atlas", "", &tasks))?;
    assert_eq!(ready_slugs(&s)?, ["agents"]);
    Ok(())
}

#[test]
fn ordered_by_priority_then_project_then_position() -> TestResult {
    let s = Scratch::new("ready-order")?;
    s.project(
        "beta",
        &note(
            "beta",
            "",
            &[
                agent("b-low", "backlog", "low", "", &["**Title:** B low"]),
                agent("b-high-2", "backlog", "high", "", &["**Title:** B high 2"]),
                agent("b-high-1", "backlog", "high", "", &["**Title:** B high 1"]),
            ]
            .concat(),
        ),
    )?;
    s.project(
        "alpha",
        &note(
            "alpha",
            "",
            &[
                agent(
                    "a-medium",
                    "backlog",
                    "medium",
                    "",
                    &["**Title:** A medium"],
                ),
                agent("a-high", "backlog", "high", "", &["**Title:** A high"]),
                agent("a-odd", "backlog", "urgent", "", &["**Title:** A odd"]),
            ]
            .concat(),
        ),
    )?;
    assert_eq!(
        ready_slugs(&s)?,
        [
            "a-high", "b-high-2", "b-high-1", "a-medium", "b-low", "a-odd"
        ]
    );
    Ok(())
}

#[test]
fn human_output_and_project_filter() -> TestResult {
    let s = Scratch::new("ready-human")?;
    s.project(
        "alpha",
        &note(
            "alpha",
            "",
            &agent("a", "backlog", "high", "", &["**Title:** First"]),
        ),
    )?;
    s.project(
        "beta",
        &note(
            "beta",
            "",
            &agent("longer-slug", "backlog", "high", "", &["**Title:** Second"]),
        ),
    )?;
    let all = s.run(&["ready"])?;
    assert_eq!(
        all.stdout,
        "backlog     a            First\nbacklog     longer-slug  Second\n"
    );
    let one = s.run(&["ready", "--project", "beta"])?;
    assert_eq!(one.stdout, "backlog     longer-slug  Second\n");
    let none = s.run(&["ready", "--project", "nope"])?;
    assert_eq!(none.code, 2);
    Ok(())
}

#[test]
fn json_rows_carry_the_documented_keys() -> TestResult {
    let s = Scratch::new("ready-json")?;
    let tasks = agent(
        "keys",
        "backlog",
        "high",
        "milestone::m1 blocked_by::external:thing",
        &["**Title:** Keys"],
    );
    s.project("atlas", &note("atlas", "", &tasks))?;
    let empty = s.run(&["ready", "--json"])?;
    assert_eq!(empty.stdout, "[]\n");

    let tasks = agent(
        "keys",
        "backlog",
        "high",
        "milestone::m1",
        &[
            "**Title:** Keys",
            "**Description:** Some words.",
            "**Acceptance:** It works.",
        ],
    );
    s.project("atlas", &note("atlas", "", &tasks))?;
    let out = s.run(&["ready", "--json"])?;
    let rows: Value = serde_json::from_str(&out.stdout)?;
    let keys: Vec<&str> = rows[0]
        .as_object()
        .ok_or("object")?
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "acceptance",
            "blocked_by",
            "description",
            "milestone",
            "owner",
            "priority",
            "project",
            "slug",
            "status",
            "title",
            "type"
        ]
    );
    assert_eq!(rows[0]["milestone"], "m1");
    assert_eq!(rows[0]["acceptance"], "It works.");
    Ok(())
}
