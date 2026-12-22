use serde_json::Value;

use crate::common::{Scratch, TestResult, note, task};

fn board() -> String {
    [
        task(
            "owner::me status::backlog priority::low type::chore slug::my-low",
            &["**Title:** My low one"],
        ),
        task(
            "owner::me status::in-progress priority::high type::chore slug::my-high",
            &["**Title:** My high one"],
        ),
        task(
            "owner::agent status::review priority::medium type::fix slug::fix-it",
            &[
                "**Title:** Fix it",
                "**Trace:** [docs/tasks/fix-it.md](x.md) · commits a1b2c3d",
            ],
        ),
        task(
            "owner::agent status::review priority::low type::fix slug::no-trace",
            &["**Title:** Nothing yet"],
        ),
        task(
            "owner::agent status::blocked priority::high type::chore slug::stuck",
            &["**Title:** Stuck", "**Note:** waiting for a key"],
        ),
        task(
            "owner::agent status::blocked priority::low type::chore slug::stuck-silently",
            &["**Title:** Stuck silently"],
        ),
        task(
            "owner::agent status::backlog priority::high type::chore slug::deferred",
            &["**Title:** Deferred on purpose"],
        ),
    ]
    .concat()
}

#[test]
fn an_empty_vault_is_all_clear() -> TestResult {
    let s = Scratch::new("daily-empty")?;
    let out = s.run(&["daily"])?;
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (0, "All clear: nothing needs your attention.\n")
    );
    Ok(())
}

#[test]
fn prints_the_three_buckets_of_an_active_project() -> TestResult {
    let s = Scratch::new("daily-brief")?;
    s.project(
        "atlas",
        &format!(
            "---\ntitle: Atlas\nproject: atlas\nstatus: active\n---\n# Atlas\n\n## Tasks\n\n{}",
            board()
        ),
    )?;
    let out = s.run(&["daily"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let rule = "-".repeat(44);
    assert_eq!(
        out.stdout,
        format!(
            "Medha Daily - 2026-12-09\n{rule}\n\
             Atlas (atlas)\n\
             \x20 [review]  fix-it (medium): Fix it -> docs/tasks/fix-it.md\n\
             \x20 [review]  no-trace (low): Nothing yet -> -\n\
             \x20 [mine]    my-high (high): My high one\n\
             \x20 [mine]    my-low (low): My low one\n\
             \x20 [blocked] stuck (high): Stuck (waiting for a key)\n\
             \x20 [blocked] stuck-silently (low): Stuck silently (no note)\n\
             \n{rule}\n6 need your attention · 2 in review · 2 mine · 2 blocked\n"
        )
    );
    Ok(())
}

#[test]
fn zero_segments_leave_the_footer() -> TestResult {
    let s = Scratch::new("daily-footer")?;
    s.project(
        "atlas",
        &note(
            "atlas",
            "",
            &task(
                "owner::me status::backlog priority::medium type::chore slug::only",
                &["**Title:** Only mine"],
            ),
        ),
    )?;
    let out = s.run(&["daily"])?;
    assert!(
        out.stdout.ends_with("1 need your attention · 1 mine\n"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn only_active_projects_count() -> TestResult {
    let s = Scratch::new("daily-active")?;
    let mine = || {
        task(
            "owner::me status::backlog priority::high type::chore slug::mine",
            &["**Title:** Mine"],
        )
    };
    for (folder, status) in [
        ("a-active", "active"),
        ("b-paused", "paused"),
        ("c-archived", "archived"),
    ] {
        s.project(
            folder,
            &format!(
                "---\nproject: {folder}\nstatus: {status}\n---\n## Tasks\n\n{}",
                mine()
            ),
        )?;
    }
    let out = s.run(&["daily", "--json"])?;
    let v: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(v["active_projects"], serde_json::json!(["a-active"]));
    assert_eq!(v["totals"]["mine"], 1);
    Ok(())
}

#[test]
fn json_has_the_documented_shape() -> TestResult {
    let s = Scratch::new("daily-json")?;
    s.project("atlas", &note("atlas", "", &board()))?;
    let out = s.run(&["daily", "--json", "--now", "2027-01-02 03:04"])?;
    let v: Value = serde_json::from_str(&out.stdout)?;
    let keys: Vec<&str> = v
        .as_object()
        .ok_or("object")?
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "active_projects",
            "archive_hints",
            "blocked",
            "date",
            "mine",
            "review",
            "totals",
            "vault"
        ]
    );
    assert_eq!(v["date"], "2027-01-02");
    assert_eq!(v["totals"]["attention"], 6);
    assert_eq!(v["mine"][0]["slug"], "my-high");
    assert_eq!(v["mine"][0]["owner"], "me");
    assert_eq!(v["review"][0]["trace"], "docs/tasks/fix-it.md");
    assert_eq!(v["blocked"][0]["note"], "waiting for a key");
    Ok(())
}

#[test]
fn done_hint_surfaces_in_json_only() -> TestResult {
    let s = Scratch::new("daily-hint")?;
    let done: String = (0..3)
        .map(|n| {
            format!(
                "- [x] #task owner::agent status::done priority::low type::chore slug::d{n}\n  **Title:** D{n}\n\n"
            )
        })
        .collect();
    s.project("atlas", &note("atlas", "", &done))?;
    let out = s.run(&["daily", "--json", "--done-hint", "2"])?;
    let v: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(
        v["archive_hints"],
        serde_json::json!([{"done": 3, "project": "atlas", "threshold": 2}])
    );
    let human = s.run(&["daily", "--done-hint", "2"])?;
    assert_eq!(human.stdout, "All clear: nothing needs your attention.\n");
    Ok(())
}

#[test]
fn stale_hours_and_done_hint_must_be_positive() -> TestResult {
    let s = Scratch::new("daily-args")?;
    for args in [
        &["daily", "--stale-hours", "0"][..],
        &["daily", "--done-hint", "0"],
        &["daily", "--stale-hours", "x"],
    ] {
        assert_eq!(s.run(args)?.code, 2, "{args:?}");
    }
    Ok(())
}

#[test]
fn a_missing_config_exits_2() -> TestResult {
    let s = Scratch::new("daily-noconfig")?;
    std::fs::remove_file(s.root.join("config").join("medha").join("config.md"))?;
    let out = s.run(&["daily"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stdout.is_empty());
    Ok(())
}

#[cfg(unix)]
#[test]
fn logs_are_never_opened() -> TestResult {
    use std::os::unix::fs::PermissionsExt;
    let s = Scratch::new("daily-logs")?;
    s.project("atlas", &note("atlas", "", &board()))?;
    let logs = s.project_dir("atlas").join("logs");
    std::fs::create_dir_all(&logs)?;
    std::fs::write(logs.join("2026-12.md"), "garbage\n")?;
    std::fs::set_permissions(&logs, std::fs::Permissions::from_mode(0o000))?;
    let out = s.run(&["daily"]);
    std::fs::set_permissions(&logs, std::fs::Permissions::from_mode(0o755))?;
    let out = out?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.starts_with("Medha Daily - 2026-12-09\n"));
    Ok(())
}

#[test]
fn nothing_is_written() -> TestResult {
    let s = Scratch::new("daily-readonly")?;
    let file = s.project("atlas", &note("atlas", "", &board()))?;
    let before = std::fs::read(&file)?;
    s.run(&["daily"])?;
    assert_eq!(std::fs::read(&file)?, before);
    assert!(!s.root.join("locks").exists());
    Ok(())
}
