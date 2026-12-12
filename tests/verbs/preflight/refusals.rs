//! The checks that must refuse: each one stops the verb with exit 8 and a reason.

use std::fs;

use super::{log, repo_at, run, script, world};
use crate::common::{TestResult, note};

#[test]
fn a_dirty_tree_is_refused_and_the_reason_is_logged() -> TestResult {
    let (scratch, repo) = world("preflight-dirty")?;
    let green = script(&scratch, "green.sh", "exit 0")?;
    fs::write(repo.join("untracked"), "two\n")?;

    let out = run(&scratch, &repo, &green, &[])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    let line = out
        .stdout
        .lines()
        .find(|line| line.starts_with("fail tree clean: "))
        .unwrap_or_default();
    assert!(line.contains("untracked"), "{}", out.stdout);
    let logged = fs::read_to_string(log(&scratch))?;
    assert!(
        logged
            .lines()
            .any(|line| line.contains("fail tree clean: ") && line.contains("untracked")),
        "{logged}"
    );
    assert!(!out.stdout.contains("ok tree clean"), "{}", out.stdout);
    Ok(())
}

#[test]
fn a_red_baseline_stops_before_the_next_check() -> TestResult {
    let (scratch, repo) = world("preflight-red")?;
    let red = script(&scratch, "red.sh", "exit 1")?;

    let out = run(&scratch, &repo, &red, &[])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert!(
        out.stdout
            .lines()
            .any(|line| line.starts_with("fail baseline green: ")),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("config readable"), "{}", out.stdout);
    let logged = fs::read_to_string(log(&scratch))?;
    assert!(logged.contains("fail baseline green: "), "{logged}");
    Ok(())
}

#[test]
fn every_spelling_of_a_wrong_host_is_refused() -> TestResult {
    for (index, form) in [
        "host::other-machine",
        "- host:: other-machine",
        "  host:: other-machine",
    ]
    .into_iter()
    .enumerate()
    {
        let (scratch, repo) = world(&format!("preflight-host{index}"))?;
        let green = script(&scratch, "green.sh", "exit 0")?;
        let text = format!(
            "{}host::this-machine\n",
            note("atlas", &format!("repo: {}\n", repo.display()), "")
        )
        .replace("host::this-machine", form);
        scratch.project("atlas", &text)?;

        let out = run(&scratch, &repo, &green, &[])?;
        assert_eq!(out.code, 8, "{form}: {}", out.stderr);
        let line = out
            .stdout
            .lines()
            .find(|line| line.starts_with("fail host matches: "))
            .unwrap_or_default();
        assert!(line.contains("other-machine"), "{form}: {}", out.stdout);
    }
    Ok(())
}

#[test]
fn a_held_lock_is_refused() -> TestResult {
    let (scratch, repo) = world("preflight-lock")?;
    let green = script(&scratch, "green.sh", "exit 0")?;
    let locks = scratch.root.join("locks");
    let dir = locks.clone();
    let env = move |name: &str| (name == "MEDHA_LOCK_DIR").then(|| dir.clone().into_os_string());
    let lock = medha::lock::lock_path(&scratch.vault, &env)?;
    fs::create_dir_all(&lock)?;
    fs::write(lock.join("pid"), format!("{}\n", std::process::id()))?;

    let out = run(&scratch, &repo, &green, &[])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    let line = out
        .stdout
        .lines()
        .find(|line| line.starts_with("fail lock free: "))
        .unwrap_or_default();
    assert!(line.contains("held by pid"), "{}", out.stdout);
    Ok(())
}

#[test]
fn a_repository_no_project_claims_and_stray_arguments_are_refused() -> TestResult {
    let (scratch, repo) = world("preflight-noproject")?;
    let green = script(&scratch, "green.sh", "exit 0")?;
    let other = repo_at(&scratch.root, "other")?;

    let out = run(&scratch, &other, &green, &[])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert!(
        out.stdout
            .lines()
            .any(|line| line.starts_with("fail lock free: no project in ")),
        "{}",
        out.stdout
    );

    let stray = run(&scratch, &repo, &green, &["atlas"])?;
    assert_eq!(stray.code, 2, "{}", stray.stderr);
    Ok(())
}

#[test]
fn a_config_without_a_vault_fails_the_third_check() -> TestResult {
    let (scratch, repo) = world("preflight-config")?;
    let green = script(&scratch, "green.sh", "exit 0")?;
    fs::write(
        scratch.root.join("config").join("medha").join("config.md"),
        "vaults: []\n",
    )?;

    let out = run(&scratch, &repo, &green, &[])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert!(
        out.stdout
            .lines()
            .any(|line| line.starts_with("fail config readable: ")),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("lock free"), "{}", out.stdout);
    Ok(())
}
