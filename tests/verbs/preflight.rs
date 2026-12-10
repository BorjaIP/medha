use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::common::{Out, Scratch, TestResult, collect, note};

const HOST: &str = "this-machine";

fn repo_at(root: &Path, name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let repo = root.join(name);
    fs::create_dir_all(&repo)?;
    fs::write(repo.join("file"), "one\n")?;
    for args in [
        &["init", "-q"][..],
        &["add", "file"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "init",
        ][..],
    ] {
        let status = Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .status()?;
        assert!(status.success(), "git {args:?}");
    }
    Ok(repo)
}

fn board(scratch: &Scratch, repo: &Path, host: &str) -> TestResult {
    let text = format!(
        "{}host::{host}\n",
        note("atlas", &format!("repo: {}\n", repo.display()), "")
    );
    scratch.project("atlas", &text)?;
    Ok(())
}

fn world(tag: &str) -> Result<(Scratch, PathBuf), Box<dyn Error>> {
    let scratch = Scratch::new(tag)?;
    let repo = repo_at(&scratch.root, "repo")?;
    board(&scratch, &repo, HOST)?;
    Ok((scratch, repo))
}

fn script(scratch: &Scratch, name: &str, body: &str) -> Result<PathBuf, Box<dyn Error>> {
    let path = scratch.root.join(name);
    fs::write(&path, format!("#!/usr/bin/env bash\n{body}\n"))?;
    Ok(path)
}

fn run(
    scratch: &Scratch,
    repo: &Path,
    baseline: &Path,
    extra: &[&str],
) -> Result<Out, Box<dyn Error>> {
    let mut args = vec!["preflight"];
    args.extend_from_slice(extra);
    let mut cmd = scratch.cmd(&args);
    cmd.env("MEDHA_REPO", repo)
        .env("MEDHA_VAULT", &scratch.vault)
        .env("XDG_STATE_HOME", scratch.root.join("state"))
        .env("MEDHA_HOST", HOST)
        .env("MEDHA_BASELINE", format!("bash {}", baseline.display()))
        .env("MEDHA_PREFLIGHT_LOG", log(scratch))
        .env_remove("MEDHA_LOCK_GRACE_SECONDS");
    collect(&mut cmd)
}

fn log(scratch: &Scratch) -> PathBuf {
    scratch.root.join("log").join("preflight.log")
}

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
fn a_clean_environment_passes_every_check() -> TestResult {
    let (scratch, repo) = world("preflight-clean")?;
    let green = script(&scratch, "green.sh", "exit 0")?;

    let out = run(&scratch, &repo, &green, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    for check in [
        "tree clean",
        "baseline green",
        "config readable",
        "lock free",
        "host matches",
        "KPI command",
    ] {
        assert!(
            out.stdout.lines().any(|line| line == format!("ok {check}")),
            "{check}: {}",
            out.stdout
        );
    }
    // the only warning a clean environment can raise is the missing forge, which is a fact
    // about the machine and not about the project
    assert!(
        out.stderr.is_empty() || out.stderr.contains("gh"),
        "{}",
        out.stderr
    );
    let logged = fs::read_to_string(log(&scratch))?;
    assert!(logged.contains(" pass"), "{logged}");
    Ok(())
}

#[test]
fn a_kpi_triple_runs_the_command_not_the_blind_spot() -> TestResult {
    let (scratch, repo) = world("preflight-kpi")?;
    let green = script(&scratch, "green.sh", "exit 0")?;
    fs::write(
        scratch.project_dir("atlas").join("loop.md"),
        "---\nproject: atlas\nkpi: \"sh -c 'exit $#' --direction up\"\n---\n\n# Loop\n\n\
         - blind:: the suite cannot see a bug it never covered\n",
    )?;

    let out = run(&scratch, &repo, &green, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.lines().any(|line| line == "ok KPI command"),
        "{}",
        out.stdout
    );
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
fn json_lists_every_check_and_the_verdict() -> TestResult {
    let (scratch, repo) = world("preflight-json")?;
    let green = script(&scratch, "green.sh", "exit 0")?;

    let out = run(&scratch, &repo, &green, &["--json"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(json["verdict"], "pass");
    assert_eq!(json["checks"].as_array().map(Vec::len), Some(6));
    assert_eq!(json["checks"][0]["check"], "tree clean");
    let warnings = json["warnings"].as_array().cloned().unwrap_or_default();
    assert!(
        warnings.len() <= 1
            && warnings
                .iter()
                .all(|warning| warning.as_str().unwrap_or("").contains("gh")),
        "{warnings:?}"
    );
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
fn a_missing_host_line_is_only_a_warning() -> TestResult {
    let scratch = Scratch::new("preflight-nohost")?;
    let repo = repo_at(&scratch.root, "repo")?;
    scratch.project(
        "atlas",
        &note("atlas", &format!("repo: {}\n", repo.display()), ""),
    )?;
    let green = script(&scratch, "green.sh", "exit 0")?;

    let out = run(&scratch, &repo, &green, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stderr.contains("warning: no host:: in "),
        "{}",
        out.stderr
    );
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
