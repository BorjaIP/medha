use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

use crate::common::{Scratch, TestResult, collect, note, read, task};

fn agent(fields: &str, title: &str) -> String {
    task(
        &format!("owner::agent priority::medium type::chore {fields}"),
        &[&format!("**Title:** {title}")],
    )
}

fn board(
    scratch: &Scratch,
    extra_frontmatter: &str,
    tasks: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    fs::create_dir_all(scratch.project_dir("atlas").join("notes"))?;
    scratch.project("atlas", &note("atlas", extra_frontmatter, tasks))
}

fn track(
    scratch: &Scratch,
    args: &[&str],
) -> Result<crate::common::Out, Box<dyn std::error::Error>> {
    let mut all = vec!["track"];
    all.extend(args);
    all.extend(["--project", "atlas"]);
    scratch.run(&all)
}

#[test]
fn without_an_argument_it_only_reads_the_board() -> TestResult {
    let scratch = Scratch::new("track-inspect")?;
    let tasks = [
        agent("status::in-progress slug::busy", "Busy"),
        agent("status::backlog priority::high slug::next-up", "Next up"),
        agent("status::done slug::finished", "Finished"),
    ]
    .concat();
    let file = board(&scratch, "", &tasks)?;
    let before = fs::read(&file)?;
    let out = track(&scratch, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "in-progress busy     Busy\nbacklog     next-up  Next up\nnext: next-up\n"
    );
    let json: Value = serde_json::from_str(&track(&scratch, &["--json"])?.stdout)?;
    assert_eq!(
        (json["action"].clone(), json["next_ready"].clone()),
        ("inspect".into(), "next-up".into())
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn a_new_task_is_created_and_started_in_one_write() -> TestResult {
    let scratch = Scratch::new("track-create")?;
    let file = board(&scratch, "", &agent("status::backlog slug::other", "Other"))?;
    let out = track(&scratch, &["Fix the login <form>", "--type", "fix"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "tracking: fix-the-login-form (backlog -> in-progress)\ncreated: fix-the-login-form\nnext: other\n"
    );
    let text = read(&file)?;
    assert!(text.contains(
        "- [ ] #task owner::agent status::in-progress priority::medium type::fix slug::fix-the-login-form\n  **Title:** Fix the login `<form>`\n  **Run:** started 2026-12-09 10:00\n  **Baseline:** skipped · no verify.md · 2026-12-09 10:00\n"
    ), "{text}");
    let log = read(&scratch.project_dir("atlas").join("logs").join("2026-12.md"))?;
    assert!(
        log.contains("· created · fix-the-login-form · agent/fix"),
        "{log}"
    );
    assert!(log.contains("· run-started · fix-the-login-form"), "{log}");
    let lint = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!((lint.code, lint.stdout.as_str()), (0, ""));
    Ok(())
}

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
fn no_start_records_the_task_and_stops() -> TestResult {
    let scratch = Scratch::new("track-no-start")?;
    let file = board(&scratch, "", &agent("status::backlog slug::other", "Other"))?;
    let out = track(
        &scratch,
        &["Look at caching", "--no-start", "--priority", "low"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.starts_with(
            "tracking: look-at-caching (backlog -> backlog)\ncreated: look-at-caching\n"
        ),
        "{}",
        out.stdout
    );
    let text = read(&file)?;
    assert!(text.contains("status::backlog priority::low type::chore slug::look-at-caching\n  **Title:** Look at caching\n"), "{text}");
    assert!(!text.contains("**Run:**"));
    assert!(
        read(&scratch.project_dir("atlas").join("logs").join("2026-12.md"))?
            .contains("· created · look-at-caching")
    );
    Ok(())
}

#[test]
fn a_full_review_queue_refuses_before_anything_is_created() -> TestResult {
    let scratch = Scratch::new("track-cap")?;
    let review = task(
        "owner::agent status::review priority::low type::chore slug::waiting",
        &["**Title:** Waiting", "**Trace:** abc1234"],
    );
    let file = board(&scratch, "review_wip_cap: 1\n", &review)?;
    let before = fs::read(&file)?;
    let refused = track(&scratch, &["Brand new work"])?;
    assert_eq!(refused.code, 7, "{}", refused.stderr);
    assert_eq!(fs::read(&file)?, before);

    let allowed = track(
        &scratch,
        &["Brand new work", "--override-wip", "urgent fix"],
    )?;
    assert_eq!(allowed.code, 0, "{}", allowed.stderr);
    assert!(read(&file)?.contains("slug::brand-new-work"));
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

#[test]
fn a_crlf_bom_board_keeps_its_bytes() -> TestResult {
    let scratch = Scratch::new("track-crlf")?;
    fs::create_dir_all(scratch.project_dir("atlas").join("notes"))?;
    let text = format!(
        "\u{feff}{}",
        note("atlas", "", &agent("status::backlog slug::other", "Other")).replace('\n', "\r\n")
    );
    let file = scratch.project("atlas", &text)?;
    assert_eq!(track(&scratch, &["New work"])?.code, 0);
    let after = fs::read_to_string(&file)?;
    assert!(
        after.starts_with(text.trim_end_matches("\r\n")),
        "{after:?}"
    );
    assert!(
        !after.replace("\r\n", "").contains('\n'),
        "a bare LF crept in: {after:?}"
    );
    Ok(())
}

#[test]
fn the_project_is_the_one_whose_repo_is_the_working_directory() -> TestResult {
    let scratch = Scratch::new("track-infer")?;
    let repo = scratch.root.join("work").join("atlas-src");
    fs::create_dir_all(&repo)?;
    let git = |args: &[&str]| -> TestResult {
        let out = collect(
            Command::new("git")
                .args(args)
                .current_dir(&repo)
                .env("GIT_CONFIG_GLOBAL", "/dev/null"),
        )?;
        assert_eq!(out.code, 0, "git {args:?}: {}", out.stderr);
        Ok(())
    };
    git(&["init", "-q", "-b", "trunk"])?;
    git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "first",
    ])?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &agent("status::backlog slug::other", "Other"),
    )?;

    let mut inferred = scratch.cmd(&["track", "Infer me"]);
    let out = collect(inferred.current_dir(&repo))?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout
            .starts_with("tracking: infer-me (backlog -> in-progress)"),
        "{}",
        out.stdout
    );
    let text = read(&file)?;
    assert!(
        text.contains(&format!(
            "**Run:** started 2026-12-09 10:00 · ended · repo {} · branch trunk",
            repo.display()
        )),
        "{text}"
    );

    let elsewhere = scratch.run(&["track", "Infer me too"])?;
    assert_eq!(elsewhere.code, 2);
    assert!(
        elsewhere.stderr.contains("--project"),
        "{}",
        elsewhere.stderr
    );
    Ok(())
}

#[test]
fn flags_that_need_something_to_track_are_refused() -> TestResult {
    let scratch = Scratch::new("track-flags")?;
    board(&scratch, "", &agent("status::backlog slug::other", "Other"))?;
    assert_eq!(track(&scratch, &["--no-start"])?.code, 2);
    assert_eq!(track(&scratch, &["x", "--start", "--no-start"])?.code, 2);
    assert_eq!(track(&scratch, &["x", "--slug", "Not_Kebab"])?.code, 2);
    assert_eq!(track(&scratch, &["!!!"])?.code, 2);
    Ok(())
}
