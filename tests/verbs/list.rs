use serde_json::Value;

use crate::common::{Scratch, TestResult, note, task};

fn board() -> String {
    let tasks = [
        task(
            "owner::agent status::backlog priority::low type::chore slug::tidy",
            &["**Title:** Tidy the README"],
        ),
        task(
            "owner::me status::review priority::high type::fix slug::fix-login-redirect",
            &["**Title:** Fix login redirect"],
        ),
        task(
            "owner::agent status::in-progress priority::high type::feature slug::export",
            &["**Title:** Add export"],
        ),
    ]
    .concat();
    note("atlas", "repo: https://github.com/acme/atlas.git\n", &tasks)
}

#[test]
fn lists_every_task_in_a_table() -> TestResult {
    let s = Scratch::new("list-table")?;
    s.project("atlas", &board())?;
    let out = s.run(&["list"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "backlog     tidy                Tidy the README\n\
         review      fix-login-redirect  Fix login redirect\n\
         in-progress export              Add export\n"
    );
    Ok(())
}

#[test]
fn an_empty_vault_prints_nothing_and_an_empty_array() -> TestResult {
    let s = Scratch::new("list-empty")?;
    let out = s.run(&["list"])?;
    assert_eq!((out.code, out.stdout.as_str()), (0, "nothing\n"));
    let json = s.run(&["list", "--json"])?;
    assert_eq!((json.code, json.stdout.as_str()), (0, "[]\n"));
    Ok(())
}

#[test]
fn filters_by_status_project_and_repo() -> TestResult {
    let s = Scratch::new("list-filters")?;
    s.project("atlas", &board())?;
    s.project(
        "zeta",
        &note(
            "zeta",
            "",
            &task(
                "owner::agent status::backlog priority::medium type::chore slug::other",
                &["**Title:** Other"],
            ),
        ),
    )?;
    let backlog = s.run(&["list", "--status", "backlog", "--json"])?;
    let rows: Value = serde_json::from_str(&backlog.stdout)?;
    let slugs: Vec<&str> = rows
        .as_array()
        .ok_or("array")?
        .iter()
        .filter_map(|r| r["slug"].as_str())
        .collect();
    assert_eq!(slugs, ["tidy", "other"]);

    let one = s.run(&["list", "--project", "zeta"])?;
    assert_eq!(one.stdout, "backlog     other  Other\n");

    for repo in [
        "acme/atlas",
        "ACME/Atlas.git",
        "https://github.com/acme/atlas",
    ] {
        let by_repo = s.run(&["list", "--repo", repo, "--status", "review"])?;
        assert_eq!(by_repo.code, 0, "{repo}: {}", by_repo.stderr);
        assert_eq!(
            by_repo.stdout,
            "review      fix-login-redirect  Fix login redirect\n"
        );
    }
    Ok(())
}

#[test]
fn waiting_on_me_is_every_task_in_review() -> TestResult {
    let s = Scratch::new("list-waiting")?;
    s.project("atlas", &board())?;
    let out = s.run(&["list", "--waiting-on", "me", "--json"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let rows: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(rows.as_array().map(Vec::len), Some(1));
    assert_eq!(rows[0]["slug"], "fix-login-redirect");
    assert_eq!(rows[0]["waiting_on"], "me");
    assert_eq!(rows[0]["owner"], "me");
    Ok(())
}

#[test]
fn json_rows_carry_the_documented_keys() -> TestResult {
    let s = Scratch::new("list-json")?;
    s.project("atlas", &board())?;
    let out = s.run(&["list", "--json", "--project", "atlas"])?;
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
            "owner", "priority", "project", "slug", "status", "title", "type"
        ]
    );
    Ok(())
}

#[test]
fn bad_filters_and_unknown_names_exit_2() -> TestResult {
    let s = Scratch::new("list-usage")?;
    s.project("atlas", &board())?;
    for args in [
        &["list", "--status", "planning"][..],
        &["list", "--waiting-on", "you"],
        &["list", "--project", "nope"],
        &["list", "--repo", "acme/none"],
        &["list", "--project", "atlas", "--repo", "acme/none"],
    ] {
        let out = s.run(args)?;
        assert_eq!(out.code, 2, "{args:?}: {}", out.stderr);
        assert!(out.stdout.is_empty(), "{args:?}");
    }
    Ok(())
}

#[test]
fn project_and_repo_that_disagree_exit_2() -> TestResult {
    let s = Scratch::new("list-disagree")?;
    s.project("atlas", &board())?;
    s.project("zeta", &note("zeta", "repo: acme/zeta\n", ""))?;
    let out = s.run(&["list", "--project", "atlas", "--repo", "acme/zeta"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    let agree = s.run(&["list", "--project", "atlas", "--repo", "acme/atlas"])?;
    assert_eq!(agree.code, 0, "{}", agree.stderr);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_symlinked_project_folder_is_refused() -> TestResult {
    let s = Scratch::new("list-symlink")?;
    let outside = s.root.join("outside").join("x");
    std::fs::create_dir_all(&outside)?;
    std::fs::write(outside.join("project.md"), board())?;
    std::os::unix::fs::symlink(&outside, s.project_dir("atlas"))?;
    for args in [&["list"][..], &["list", "--project", "atlas"], &["ready"]] {
        let out = s.run(args)?;
        assert_eq!(out.code, 2, "{args:?}: {}", out.stderr);
        assert!(out.stdout.is_empty());
    }
    Ok(())
}

#[test]
fn a_ledger_that_is_not_text_exits_4_or_2_never_0() -> TestResult {
    let s = Scratch::new("list-binary")?;
    let file = s.project("atlas", "")?;
    std::fs::write(&file, b"---\nproject: atlas\n---\n\x00\x01")?;
    let out = s.run(&["list"])?;
    assert_ne!(out.code, 0);
    assert!(out.stdout.is_empty());
    Ok(())
}

#[test]
fn the_ledger_is_not_touched() -> TestResult {
    let s = Scratch::new("list-readonly")?;
    let file = s.project("atlas", &board())?;
    let before = std::fs::read(&file)?;
    s.run(&["list"])?;
    s.run(&["ready"])?;
    assert_eq!(std::fs::read(&file)?, before);
    Ok(())
}
