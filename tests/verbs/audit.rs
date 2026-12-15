use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::common::{Out, Scratch, TestResult, note, task};

fn git(dir: &Path, args: &[&str]) -> Result<Output, Box<dyn Error>> {
    Ok(Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()?)
}

fn git_repo(scratch: &Scratch) -> Result<PathBuf, Box<dyn Error>> {
    let dir = scratch.root.join("repo");
    fs::create_dir_all(&dir)?;
    git(&dir, &["init", "-q"])?;
    Ok(dir)
}

fn commit(dir: &Path, file: &str, message: &str) -> Result<String, Box<dyn Error>> {
    fs::write(dir.join(file), format!("{file}\n"))?;
    git(dir, &["add", "-A"])?;
    git(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            message,
        ],
    )?;
    let out = git(dir, &["rev-parse", "--short", "HEAD"])?;
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

fn board(scratch: &Scratch, tasks: &str) -> Result<PathBuf, Box<dyn Error>> {
    scratch.project("atlas", &note("atlas", "", tasks))
}

fn audit(scratch: &Scratch, repo: &Path, strict: bool) -> Result<Out, Box<dyn Error>> {
    let repo = repo.to_string_lossy().into_owned();
    let mut args = vec!["audit", "--repo", repo.as_str(), "--since", "10 years ago"];
    if strict {
        args.push("--strict");
    }
    scratch.run(&args)
}

const IDLE: &str = "owner::agent status::backlog priority::high type::chore slug::wire-it";

#[test]
fn a_commit_no_task_claims_is_reported_and_only_reported() -> TestResult {
    let scratch = Scratch::new("audit-unclaimed")?;
    let repo = git_repo(&scratch)?;
    let sha = commit(&repo, "a.txt", "first commit")?;
    board(&scratch, &task(IDLE, &["**Title:** wire it"]))?;
    let out = audit(&scratch, &repo, false)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        format!(
            "{sha:<9} {:<11} first commit\n\n1 commit(s) since 10 years ago, 1 with no task claiming them\n",
            "NO TASK"
        )
    );
    Ok(())
}

#[test]
fn strict_exits_one_while_a_commit_is_unclaimed() -> TestResult {
    let scratch = Scratch::new("audit-strict")?;
    let repo = git_repo(&scratch)?;
    commit(&repo, "a.txt", "first commit")?;
    board(&scratch, &task(IDLE, &["**Title:** wire it"]))?;
    let out = audit(&scratch, &repo, true)?;
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert!(out.stdout.contains("NO TASK"), "{}", out.stdout);
    Ok(())
}

#[test]
fn a_trace_naming_the_sha_claims_the_commit() -> TestResult {
    let scratch = Scratch::new("audit-trace")?;
    let repo = git_repo(&scratch)?;
    let sha = commit(&repo, "a.txt", "first commit")?;
    let trace = format!("**Trace:** commit {sha}");
    board(
        &scratch,
        &task(
            "owner::agent status::done priority::high type::fix slug::claimed",
            &["**Title:** claimed", trace.as_str()],
        ),
    )?;
    let out = audit(&scratch, &repo, true)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(!out.stdout.contains("NO TASK"), "{}", out.stdout);
    assert!(
        out.stdout.starts_with(&format!("{sha:<9} {:<11}", "trace")),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn a_trace_alone_claims_a_commit_made_without_a_hook() -> TestResult {
    let scratch = Scratch::new("audit-trace-later")?;
    let repo = git_repo(&scratch)?;
    let first = commit(&repo, "a.txt", "first commit")?;
    let first_trace = format!("**Trace:** commit {first}");
    board(
        &scratch,
        &task(
            "owner::agent status::done priority::high type::fix slug::wire-it",
            &["**Title:** wire it", first_trace.as_str()],
        ),
    )?;
    let second = commit(&repo, "b.txt", "second commit")?;
    let before = audit(&scratch, &repo, true)?;
    assert_eq!(before.code, 1, "{}", before.stderr);
    assert!(
        before.stdout.contains(&second) && before.stdout.contains("NO TASK"),
        "{}",
        before.stdout
    );
    let second_trace = format!("**Trace:** commit {second}");
    board(
        &scratch,
        &format!(
            "{}{}",
            task(
                "owner::agent status::done priority::high type::fix slug::wire-it",
                &["**Title:** wire it", first_trace.as_str()],
            ),
            task(
                "owner::agent status::done priority::low type::chore slug::names-it",
                &["**Title:** names it", second_trace.as_str()],
            ),
        ),
    )?;
    let after = audit(&scratch, &repo, true)?;
    assert_eq!(after.code, 0, "{}", after.stderr);
    assert!(!after.stdout.contains("NO TASK"), "{}", after.stdout);
    Ok(())
}

#[test]
fn a_sha_in_a_note_is_not_a_receipt() -> TestResult {
    let scratch = Scratch::new("audit-note")?;
    let repo = git_repo(&scratch)?;
    let sha = commit(&repo, "a.txt", "chore: untracked change")?;
    let note_line = format!("**Note:** built at {sha}");
    board(
        &scratch,
        &task(
            "owner::agent status::backlog priority::low type::chore slug::noise",
            &["**Title:** noise", note_line.as_str()],
        ),
    )?;
    let out = audit(&scratch, &repo, false)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.contains(&sha) && out.stdout.contains("NO TASK"),
        "{}",
        out.stdout
    );
    assert_eq!(audit(&scratch, &repo, true)?.code, 1);
    Ok(())
}

#[test]
fn an_archived_task_still_claims_its_commit() -> TestResult {
    let scratch = Scratch::new("audit-archived")?;
    let repo = git_repo(&scratch)?;
    let sha = commit(&repo, "a.txt", "first commit")?;
    board(&scratch, &task(IDLE, &["**Title:** wire it"]))?;
    let logs = scratch.project_dir("atlas").join("logs");
    fs::create_dir_all(&logs)?;
    fs::write(
        logs.join("2026-12.md"),
        format!(
            "## 2026-12-07 10:00 · archived · archived-one\n\n\
             - [x] #task owner::agent status::done priority::high type::fix slug::archived-one\n  \
             **Title:** archived one\n  \
             **Trace:** commit {sha}\n"
        ),
    )?;
    let out = audit(&scratch, &repo, true)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("trace"), "{}", out.stdout);
    assert!(!out.stdout.contains("NO TASK"), "{}", out.stdout);
    Ok(())
}
