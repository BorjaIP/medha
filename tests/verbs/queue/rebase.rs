use std::fs;
use std::path::Path;

use crate::common::{Scratch, TestResult, read};
use crate::queue::{LESSON, board, fake_gh_answers, git, repo_on_a_branch, review, run_with_path};

fn move_main(repo: &Path) -> Result<String, Box<dyn std::error::Error>> {
    git(repo, &["checkout", "-q", "trunk"])?;
    fs::write(repo.join("z.txt"), "zero\n")?;
    git(repo, &["add", "-A"])?;
    git(repo, &["commit", "-q", "-m", "zero"])?;
    let tip = git(repo, &["rev-parse", "HEAD"])?;
    git(repo, &["update-ref", "refs/remotes/origin/main", &tip])?;
    Ok(tip)
}

fn rebase(repo: &Path) -> Result<String, Box<dyn std::error::Error>> {
    git(repo, &["checkout", "-q", "feat"])?;
    git(repo, &["rebase", "-q", "trunk"])?;
    git(repo, &["rev-parse", "--short", "HEAD"])
}

fn squash_into_main(repo: &Path) -> Result<String, Box<dyn std::error::Error>> {
    git(repo, &["checkout", "-q", "trunk"])?;
    git(repo, &["merge", "-q", "--squash", "feat"])?;
    git(repo, &["commit", "-q", "-m", "feat squashed"])?;
    let tip = git(repo, &["rev-parse", "HEAD"])?;
    git(repo, &["update-ref", "refs/remotes/origin/main", &tip])?;
    Ok(tip)
}

#[cfg(unix)]
#[test]
fn a_rebased_branch_closes_through_the_pull_request_its_trace_names() -> TestResult {
    let scratch = Scratch::new("queue-rebased-pr")?;
    let (repo, _base, head) = repo_on_a_branch(&scratch)?;
    move_main(&repo)?;
    rebase(&repo)?;
    let landed = squash_into_main(&repo)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review(
            "rewritten",
            &[
                &format!("**Run:** outcome passed · sha:{head}"),
                &format!("**Trace:** commit {head} (PR #21)"),
            ],
        ),
    )?;
    let gh = fake_gh_answers(
        &scratch.root.join("gh-rebased"),
        &[(
            21,
            &format!(r#"{{"state":"MERGED","mergeCommit":{{"oid":"{landed}"}}}}"#),
        )],
    )?;

    let out = run_with_path(&scratch, &gh, &["queue", "--accept-merged", "atlas"])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout.contains("  rewritten · PR #21\n"),
        "{}",
        out.stdout
    );
    assert!(
        read(&file)?.contains("status::review"),
        "--dry-run closed it"
    );

    let out = run_with_path(
        &scratch,
        &gh,
        &[
            "queue",
            "--accept-merged",
            "atlas",
            "--yes",
            "--lesson",
            LESSON,
        ],
    )?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("rewritten: done"), "{}", out.stdout);
    assert!(
        read(&file)?.contains("status::done priority::low type::chore slug::rewritten"),
        "{}",
        read(&file)?
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_receipt_sha_this_clone_lost_closes_through_the_pull_request_url() -> TestResult {
    let scratch = Scratch::new("queue-rebased-url")?;
    let (repo, _base, _head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review(
            "lost",
            &[
                "**Run:** outcome passed · sha:abc1234",
                "**Trace:** PR [#22](https://github.com/o/r/pull/22) · squash-merged",
            ],
        ),
    )?;
    let gh = fake_gh_answers(
        &scratch.root.join("gh-url"),
        &[(
            22,
            r#"{"state":"MERGED","mergeCommit":{"oid":"0123456789abcdef0123456789abcdef01234567"}}"#,
        )],
    )?;

    let out = run_with_path(&scratch, &gh, &["queue", "--accept-merged", "atlas"])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("  lost · PR #22\n"), "{}", out.stdout);
    let out = run_with_path(
        &scratch,
        &gh,
        &[
            "queue",
            "--accept-merged",
            "atlas",
            "--yes",
            "--lesson",
            LESSON,
        ],
    )?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(read(&file)?.contains("status::done priority::low type::chore slug::lost"));
    Ok(())
}

#[test]
fn a_rebased_branch_that_did_not_land_refuses_a_hand_close_with_exit_six() -> TestResult {
    let scratch = Scratch::new("queue-rebased-unmerged")?;
    let (repo, _base, head) = repo_on_a_branch(&scratch)?;
    move_main(&repo)?;
    rebase(&repo)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review(
            "rewritten",
            &[
                &format!("**Run:** outcome passed · sha:{head}"),
                &format!("**Trace:** commit {head}"),
            ],
        ),
    )?;
    let before = read(&file)?;

    let out = scratch.run(&[
        "queue",
        "--accept",
        "atlas",
        "rewritten",
        "--lesson",
        LESSON,
    ])?;
    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("[stale]"), "{}", out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}
