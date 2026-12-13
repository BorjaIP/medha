use std::fs;
use std::path::PathBuf;

use crate::common::{Scratch, TestResult, note, task};

use super::{BASELINE, RUNNING, commit, git, review};

struct Work {
    repo: PathBuf,
    base: String,
    on_branch: String,
    on_main: String,
}

fn work(scratch: &Scratch) -> Result<Work, Box<dyn std::error::Error>> {
    let repo = scratch.root.join("work");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    let base = commit(&repo, "one\n")?;
    git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"])?;
    git(&repo, &["checkout", "-q", "-b", "task/x"])?;
    let on_branch = commit(&repo, "two\n")?;
    git(&repo, &["checkout", "-q", "main"])?;
    let on_main = commit(&repo, "three\n")?;
    Ok(Work {
        repo,
        base,
        on_branch,
        on_main,
    })
}

fn board(
    scratch: &Scratch,
    work: &Work,
    branch: &str,
    sha: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let run = format!(
        "**Run:** started 2026-12-09 09:00 \u{b7} branch {branch} \u{b7} base {} \u{b7} outcome passed \u{b7} sha:{sha}",
        work.base
    );
    scratch.project(
        "atlas",
        &note(
            "atlas",
            &format!("repo: {}\n", work.repo.display()),
            &task(RUNNING, &["**Title:** Wire it", BASELINE, &run]),
        ),
    )
}

#[test]
fn a_pass_stamped_on_another_branch_is_refused() -> TestResult {
    let scratch = Scratch::new("review-off-branch")?;
    let work = work(&scratch)?;
    let file = board(&scratch, &work, "task/x", &work.on_main)?;
    let before = fs::read(&file)?;
    let out = review(&scratch, "wire-it")?;
    assert_eq!(out.code, 6, "{}", out.stderr);
    assert!(
        out.stderr
            .contains(&format!("{} is not on task/x", work.on_main)),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn a_pass_that_predates_the_work_is_refused() -> TestResult {
    let scratch = Scratch::new("review-before-base")?;
    let work = work(&scratch)?;
    let file = board(&scratch, &work, "task/x", &work.base)?;
    let before = fs::read(&file)?;
    let out = review(&scratch, "wire-it")?;
    assert_eq!(out.code, 6, "{}", out.stderr);
    assert!(out.stderr.contains("predates"), "{}", out.stderr);
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn a_pass_on_the_branch_after_its_base_moves_to_review() -> TestResult {
    let scratch = Scratch::new("review-on-branch")?;
    let work = work(&scratch)?;
    git(&work.repo, &["checkout", "-q", "task/x"])?;
    let file = board(&scratch, &work, "task/x", &work.on_branch)?;
    let out = review(&scratch, "wire-it")?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(fs::read_to_string(&file)?.contains("status::review"));
    Ok(())
}

#[test]
fn a_branch_that_is_gone_falls_back_and_says_so() -> TestResult {
    let scratch = Scratch::new("review-branch-gone")?;
    let work = work(&scratch)?;
    let file = board(&scratch, &work, "task/gone", &work.on_main)?;
    let out = review(&scratch, "wire-it")?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stderr.contains("task/gone no longer exists"),
        "{}",
        out.stderr
    );
    assert!(fs::read_to_string(&file)?.contains("status::review"));
    Ok(())
}
