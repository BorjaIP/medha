use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::{Out, Scratch, TestResult, collect, note, read};

fn git(repo: &Path, args: &[&str]) -> Result<String, Box<dyn Error>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()?;
    if !output.status.success() {
        return Err(format!("git {args:?}: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned())
}

fn commit(repo: &Path, message: &str) -> Result<String, Box<dyn Error>> {
    git(repo, &["add", "-A"])?;
    git(
        repo,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            message,
        ],
    )?;
    git(repo, &["rev-parse", "HEAD"])
}

fn repo_with_origin(scratch: &Scratch) -> Result<PathBuf, Box<dyn Error>> {
    let repo = scratch.root.join("repo");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    fs::write(repo.join("kpi.txt"), "42\n")?;
    fs::write(repo.join("base.txt"), "base\n")?;
    let head = commit(&repo, "init")?;
    git(&repo, &["update-ref", "refs/remotes/origin/main", &head])?;
    Ok(repo)
}

fn branch_adding(repo: &Path, name: &str, file: &str) -> Result<(), Box<dyn Error>> {
    git(repo, &["checkout", "-q", "-b", name])?;
    fs::write(repo.join(file), format!("{name}\n"))?;
    commit(repo, name)?;
    git(repo, &["checkout", "-q", "main"])?;
    Ok(())
}

fn world(tag: &str) -> Result<(Scratch, PathBuf), Box<dyn Error>> {
    let scratch = Scratch::new(tag)?;
    let repo = repo_with_origin(&scratch)?;
    scratch.project(
        "atlas",
        &note("atlas", &format!("repo: {}\n", repo.display()), ""),
    )?;
    fs::write(
        scratch.project_dir("atlas").join("loop.md"),
        "---\nproject: atlas\nkpi: \"cat kpi.txt --direction up\"\n---\n# Loop\n\n- blind:: the kpi cannot see the e2e that never ran\n",
    )?;
    Ok((scratch, repo))
}

fn round(scratch: &Scratch, e2e: &str, extra: &[&str]) -> Result<Out, Box<dyn Error>> {
    let mut args = vec!["round", "--project", "atlas", "--e2e", e2e];
    args.extend_from_slice(extra);
    scratch.run(&args)
}

fn preflight(scratch: &Scratch, repo: &Path) -> Result<Out, Box<dyn Error>> {
    let green = scratch.root.join("green.sh");
    fs::write(&green, "#!/usr/bin/env bash\nexit 0\n")?;
    let mut cmd = scratch.cmd(&["preflight"]);
    cmd.env("MEDHA_REPO", repo)
        .env("MEDHA_VAULT", &scratch.vault)
        .env("XDG_STATE_HOME", scratch.root.join("state"))
        .env("MEDHA_HOST", "this-machine")
        .env("MEDHA_BASELINE", format!("bash {}", green.display()))
        .env("MEDHA_PREFLIGHT_LOG", scratch.root.join("preflight.log"));
    collect(&mut cmd)
}

#[test]
fn two_branches_merge_and_the_stamp_carries_the_sha_and_the_kpi_command() -> TestResult {
    let (scratch, repo) = world("round-ok")?;
    branch_adding(&repo, "one", "one.txt")?;
    branch_adding(&repo, "two", "two.txt")?;

    let out = round(
        &scratch,
        "test -f one.txt && test -f two.txt",
        &["--branch", "one", "--branch", "two"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);

    let loop_md = scratch.project_dir("atlas").join("loop.md");
    let text = read(&loop_md)?;
    let sha = git(&repo, &["rev-parse", "round/2026-12-09"])?;
    let stamp = format!(
        "**Round:** 2026-12-09 · e2e ok · exit 0 · kpi 42 (cat kpi.txt) · commit {sha} · branches one,two"
    );
    assert!(text.contains(&stamp), "{text}");
    assert_eq!(text.matches("**Round:**").count(), 1, "{text}");
    assert_eq!(
        git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"])?,
        "round/2026-12-09"
    );
    assert!(repo.join("one.txt").is_file());
    assert!(repo.join("two.txt").is_file());
    Ok(())
}

#[test]
fn a_failing_e2e_exits_five_stamps_failed_and_preflight_refuses_until_ok() -> TestResult {
    let (scratch, repo) = world("round-fail")?;
    branch_adding(&repo, "one", "one.txt")?;

    let out = round(&scratch, "echo boom; exit 3", &["--branch", "one"])?;
    assert_eq!(out.code, 5, "{}", out.stderr);
    let loop_md = scratch.project_dir("atlas").join("loop.md");
    let text = read(&loop_md)?;
    assert!(text.contains("e2e failed · exit 3"), "{text}");
    assert_eq!(text.matches("**Round:**").count(), 1, "{text}");

    let refused = preflight(&scratch, &repo)?;
    assert_eq!(refused.code, 8, "{}", refused.stderr);
    assert!(
        refused.stdout.contains("fail round green"),
        "{}",
        refused.stdout
    );
    assert!(refused.stdout.contains("e2e failed"), "{}", refused.stdout);

    let again = round(&scratch, "true", &["--branch", "one"])?;
    assert_eq!(again.code, 0, "{}", again.stderr);
    let text = read(&loop_md)?;
    assert!(text.contains("e2e ok"), "{text}");
    assert_eq!(text.matches("**Round:**").count(), 1, "{text}");

    let allowed = preflight(&scratch, &repo)?;
    assert_eq!(allowed.code, 0, "{}", allowed.stdout);
    Ok(())
}

#[test]
fn a_dirty_tree_is_refused_before_anything_is_created() -> TestResult {
    let (scratch, repo) = world("round-dirty")?;
    branch_adding(&repo, "one", "one.txt")?;
    fs::write(repo.join("untracked.txt"), "dirty\n")?;
    let loop_md = scratch.project_dir("atlas").join("loop.md");
    let before = read(&loop_md)?;

    let out = round(&scratch, "true", &["--branch", "one"])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(out.stderr.contains("not clean"), "{}", out.stderr);
    assert!(out.stderr.contains("untracked.txt"), "{}", out.stderr);
    assert!(
        git(
            &repo,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "refs/heads/round/2026-12-09"
            ]
        )
        .is_err()
    );
    assert_eq!(read(&loop_md)?, before);
    Ok(())
}

#[test]
fn a_missing_branch_and_an_unborn_origin_main_are_refused() -> TestResult {
    let (scratch, repo) = world("round-refuse")?;

    let out = round(&scratch, "true", &["--branch", "nope"])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(
        out.stderr.contains("branch 'nope' does not exist"),
        "{}",
        out.stderr
    );

    git(&repo, &["update-ref", "-d", "refs/remotes/origin/main"])?;
    let out = round(&scratch, "true", &[])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(
        out.stderr.contains("origin/main does not exist"),
        "{}",
        out.stderr
    );
    Ok(())
}

#[test]
fn a_dry_run_prints_the_plan_and_writes_nothing() -> TestResult {
    let (scratch, repo) = world("round-dry")?;
    branch_adding(&repo, "one", "one.txt")?;
    let loop_md = scratch.project_dir("atlas").join("loop.md");
    let text = read(&loop_md)?;
    let text = text.replacen(
        "---\n# Loop",
        "boundary: only kpi.txt changes enforcement: verify\n---\n# Loop",
        1,
    );
    fs::write(&loop_md, text)?;
    let before = read(&loop_md)?;

    let out = round(&scratch, "true", &["--branch", "one", "--dry-run"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout
            .contains("round round/2026-12-09 from origin/main"),
        "{}",
        out.stdout
    );
    assert!(out.stdout.contains("merge one"), "{}", out.stdout);
    assert!(out.stdout.contains("e2e true"), "{}", out.stdout);
    assert!(out.stdout.contains("kpi cat kpi.txt"), "{}", out.stdout);
    assert!(
        out.stdout
            .contains("boundary: only kpi.txt changes enforcement: verify"),
        "{}",
        out.stdout
    );
    assert!(
        git(
            &repo,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "refs/heads/round/2026-12-09"
            ]
        )
        .is_err()
    );
    assert_eq!(read(&loop_md)?, before);
    Ok(())
}

#[test]
fn a_body_kpi_line_is_not_a_declaration() -> TestResult {
    let (scratch, _repo) = world("round-bodykpi")?;
    let loop_md = scratch.project_dir("atlas").join("loop.md");
    fs::write(
        &loop_md,
        "---\nproject: atlas\n---\n# Loop\n\n- kpi:: cat kpi.txt direction:: up\n",
    )?;

    let out = round(&scratch, "true", &["--dry-run"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("kpi not declared"), "{}", out.stdout);
    assert!(!out.stdout.contains("kpi cat kpi.txt"), "{}", out.stdout);
    Ok(())
}

#[test]
fn a_conflict_exits_five_and_leaves_the_merge_unresolved() -> TestResult {
    let (scratch, repo) = world("round-conflict")?;
    branch_adding(&repo, "one", "same.txt")?;
    branch_adding(&repo, "two", "same.txt")?;
    let loop_md = scratch.project_dir("atlas").join("loop.md");
    let before = read(&loop_md)?;

    let out = round(&scratch, "true", &["--branch", "one", "--branch", "two"])?;
    assert_eq!(out.code, 5, "{}", out.stderr);
    assert!(out.stderr.contains("merge of two failed"), "{}", out.stderr);
    assert!(git(&repo, &["rev-parse", "--verify", "MERGE_HEAD"]).is_ok());
    assert!(git(&repo, &["status", "--porcelain"])?.contains("same.txt"));
    assert_eq!(read(&loop_md)?, before);
    Ok(())
}

#[test]
fn a_loop_without_a_kpi_line_stamps_not_declared() -> TestResult {
    let (scratch, repo) = world("round-nokpi")?;
    branch_adding(&repo, "one", "one.txt")?;
    let loop_md = scratch.project_dir("atlas").join("loop.md");
    fs::write(&loop_md, "---\nproject: atlas\n---\n# Loop\n")?;

    let out = round(&scratch, "true", &["--branch", "one"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&loop_md)?;
    assert!(text.contains("kpi not declared"), "{text}");
    assert_eq!(text.matches("**Round:**").count(), 1, "{text}");
    Ok(())
}
