use std::fs;
use std::path::{Path, PathBuf};

use crate::common::{Out, Scratch, TestResult, note, read, task};
use crate::queue::{fake_gh_answers, run_with_path};

use super::{BASELINE, RUNNING, git};

struct Work {
    repo: PathBuf,
    base: String,
    head: String,
    foreign: String,
    merge: String,
    squash: String,
    squash_head: String,
}

fn commit_file(repo: &Path, name: &str, text: &str) -> Result<String, Box<dyn std::error::Error>> {
    fs::write(repo.join(name), text)?;
    git(repo, &["add", "-A"])?;
    git(repo, &["commit", "-q", "-m", text.trim()])?;
    git(repo, &["rev-parse", "HEAD"])
}

fn repository(scratch: &Scratch) -> Result<Work, Box<dyn std::error::Error>> {
    let repo = scratch.root.join("work");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    commit_file(&repo, "a.txt", "one\n")?;
    let base = git(&repo, &["rev-parse", "HEAD"])?;
    git(&repo, &["update-ref", "refs/remotes/origin/main", &base])?;
    git(&repo, &["checkout", "-q", "-b", "other"])?;
    commit_file(&repo, "b.txt", "foreign\n")?;
    git(&repo, &["checkout", "-q", "main"])?;
    git(
        &repo,
        &["merge", "-q", "--no-ff", "-m", "merge other", "other"],
    )?;
    let foreign = git(&repo, &["rev-parse", "HEAD"])?;
    git(&repo, &["checkout", "-q", "-b", "task/x", &base])?;
    let head = commit_file(&repo, "c.txt", "two\n")?;
    git(&repo, &["checkout", "-q", "main"])?;
    git(
        &repo,
        &["merge", "-q", "--no-ff", "-m", "merge task/x", "task/x"],
    )?;
    let merge = git(&repo, &["rev-parse", "HEAD"])?;
    git(&repo, &["checkout", "-q", "-b", "task/y", &base])?;
    let squash_head = commit_file(&repo, "d.txt", "squashed\n")?;
    git(&repo, &["checkout", "-q", "main"])?;
    git(&repo, &["merge", "-q", "--squash", "task/y"])?;
    git(&repo, &["commit", "-q", "-m", "squash task/y"])?;
    let squash = git(&repo, &["rev-parse", "HEAD"])?;
    git(&repo, &["update-ref", "refs/remotes/origin/main", &squash])?;
    Ok(Work {
        repo,
        base,
        head,
        foreign,
        merge,
        squash,
        squash_head,
    })
}

fn board(
    scratch: &Scratch,
    work: &Work,
    trace: &str,
    sha: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let run = format!("**Run:** started 2026-12-09 09:00 \u{b7} outcome passed \u{b7} sha:{sha}");
    scratch.project(
        "atlas",
        &note(
            "atlas",
            &format!("repo: {}\n", work.repo.display()),
            &task(RUNNING, &["**Title:** Wire it", BASELINE, &run, trace]),
        ),
    )
}

fn merged(merge: &str, head: &str) -> String {
    format!(
        "{{\"state\":\"MERGED\",\"mergeCommit\":{{\"oid\":\"{merge}\"}},\"headRefOid\":\"{head}\"}}"
    )
}

fn review(scratch: &Scratch, bin: &Path, slug: &str) -> Result<Out, Box<dyn std::error::Error>> {
    run_with_path(scratch, bin, &["review", slug, "--project", "atlas"])
}

#[cfg(unix)]
#[test]
fn a_sha_from_another_pull_request_is_refused() -> TestResult {
    let scratch = Scratch::new("review-foreign")?;
    let work = repository(&scratch)?;
    let file = board(&scratch, &work, "**Trace:** landed as PR #7", &work.foreign)?;
    let before = read(&file)?;
    let bin = fake_gh_answers(
        &scratch.root.join("gh"),
        &[(7, &merged(&work.merge, &work.head))],
    )?;

    let out = review(&scratch, &bin, "wire-it")?;

    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(out.stderr.contains(&work.foreign), "{}", out.stderr);
    assert!(out.stderr.contains("#7"), "{}", out.stderr);
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[cfg(unix)]
#[test]
fn the_head_the_merge_and_a_commit_the_head_holds_pass() -> TestResult {
    for tag in ["head", "merge", "contained", "squash"] {
        let scratch = Scratch::new(&format!("review-foreign-{tag}"))?;
        let work = repository(&scratch)?;
        let (number, answer, sha) = match tag {
            "merge" => (7, merged(&work.merge, &work.head), work.merge.clone()),
            "contained" => (7, merged(&work.merge, &work.head), work.base.clone()),
            "squash" => (
                8,
                merged(&work.squash, &work.squash_head),
                work.squash.clone(),
            ),
            _ => (7, merged(&work.merge, &work.head), work.head.clone()),
        };
        let trace = format!("**Trace:** landed as PR #{number}");
        let file = board(&scratch, &work, &trace, &sha)?;
        let bin = fake_gh_answers(&scratch.root.join("gh"), &[(number, &answer)])?;

        let out = review(&scratch, &bin, "wire-it")?;

        assert_eq!(out.code, 0, "{tag}: {}\n{}", out.stdout, out.stderr);
        assert!(read(&file)?.contains("status::review"), "{tag}");
    }
    Ok(())
}

#[test]
fn a_row_that_names_no_pull_request_keeps_the_base_only_rule() -> TestResult {
    let scratch = Scratch::new("review-foreign-none")?;
    let work = repository(&scratch)?;
    let file = board(&scratch, &work, "**Trace:** the work itself", &work.head)?;

    let out = scratch.run(&["review", "wire-it", "--project", "atlas"])?;

    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert_eq!(out.stdout, "taste: none\nwire-it: review\n");
    assert!(read(&file)?.contains("status::review"));

    let scratch = Scratch::new("review-foreign-none-stale")?;
    let work = repository(&scratch)?;
    let lost = "0123456789abcdef0123456789abcdef01234567";
    let file = board(&scratch, &work, "**Trace:** the work itself", lost)?;
    let before = read(&file)?;

    let out = scratch.run(&["review", "wire-it", "--project", "atlas"])?;

    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("no longer matches the head"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_gh_that_cannot_answer_leaves_todays_checks_alone() -> TestResult {
    let scratch = Scratch::new("review-foreign-unasked")?;
    let work = repository(&scratch)?;
    let file = board(&scratch, &work, "**Trace:** landed as PR #7", &work.base)?;
    let bin = fake_gh_answers(&scratch.root.join("gh"), &[])?;

    let out = review(&scratch, &bin, "wire-it")?;

    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert_eq!(out.stdout, "taste: none\nwire-it: review\n");
    assert!(read(&file)?.contains("status::review"));

    let scratch = Scratch::new("review-foreign-unasked-stale")?;
    let work = repository(&scratch)?;
    let lost = "0123456789abcdef0123456789abcdef01234567";
    let file = board(&scratch, &work, "**Trace:** landed as PR #7", lost)?;
    let before = read(&file)?;
    let bin = fake_gh_answers(&scratch.root.join("gh-unasked"), &[])?;

    let out = review(&scratch, &bin, "wire-it")?;

    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("no longer matches the head"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&file)?, before);
    Ok(())
}
