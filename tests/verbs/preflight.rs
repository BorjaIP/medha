use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::common::{Out, Scratch, TestResult, collect, note};
mod refusals;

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
    let marker = scratch.root.join("kpi-ran");
    fs::write(
        scratch.project_dir("atlas").join("loop.md"),
        format!(
            "---\nproject: atlas\nkpi: \"sh -c 'touch {}' --direction up\"\n---\n\n# Loop\n\n\
             - blind:: the suite cannot see a bug it never covered\n",
            marker.display()
        ),
    )?;

    let out = run(&scratch, &repo, &green, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.lines().any(|line| line == "ok KPI command"),
        "{}",
        out.stdout
    );
    assert!(marker.is_file(), "the command did not run");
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
