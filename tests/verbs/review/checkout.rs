use std::fs;
use std::path::{Path, PathBuf};

use crate::common::{Scratch, TestResult, note, read, task};

use super::{BASELINE, RUNNING, commit, git, review};

fn repo_on_a_branch(scratch: &Scratch) -> Result<(PathBuf, String), Box<dyn std::error::Error>> {
    let repo = scratch.root.join("main");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    commit(&repo, "one\n")?;
    git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"])?;
    git(&repo, &["checkout", "-q", "-b", "feat"])?;
    let head = commit(&repo, "two\n")?;
    Ok((repo, head))
}

fn board_with_a_run(
    scratch: &Scratch,
    repo: &Path,
    run: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    scratch.project(
        "atlas",
        &note(
            "atlas",
            &format!("repo: {}\n", repo.display()),
            &task(RUNNING, &["**Title:** Wire it", BASELINE, run]),
        ),
    )
}

fn pass_in(head: &str, checkout: &Path) -> String {
    format!(
        "**Run:** started 2026-12-09 09:00 \u{b7} outcome passed \u{b7} sha:{head} \u{b7} checkout:{}",
        checkout.display()
    )
}

#[test]
fn a_pass_is_judged_against_the_checkout_the_run_names() -> TestResult {
    let scratch = Scratch::new("review-checkout-worktree")?;
    let (repo, head) = repo_on_a_branch(&scratch)?;
    git(&repo, &["worktree", "add", "-q", "../wt"])?;
    let checkout = scratch.root.join("wt");
    git(&repo, &["checkout", "-q", "main"])?;
    commit(&repo, "three\n")?;
    let file = board_with_a_run(&scratch, &repo, &pass_in(&head, &checkout))?;
    let out = review(&scratch, "wire-it")?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(read(&file)?.contains("status::review"));
    Ok(())
}

#[test]
fn a_checkout_that_is_not_there_refuses_and_names_the_path() -> TestResult {
    let scratch = Scratch::new("review-checkout-missing")?;
    let (repo, head) = repo_on_a_branch(&scratch)?;
    let checkout = scratch.root.join("gone");
    let file = board_with_a_run(&scratch, &repo, &pass_in(&head, &checkout))?;
    let before = fs::read(&file)?;
    let out = review(&scratch, "wire-it")?;
    assert_eq!(out.code, 6, "{}", out.stderr);
    assert!(
        out.stderr
            .contains(&format!("checkout '{}'", checkout.display())),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("is not an absolute path that exists"),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}
