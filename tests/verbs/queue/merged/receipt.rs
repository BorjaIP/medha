use crate::common::{Scratch, TestResult, read};
use crate::queue::{LESSON, board, fake_gh_answers, repo_on_a_branch, review, run_with_path};

#[test]
fn a_landed_task_with_no_receipt_is_listed_and_not_closed() -> TestResult {
    let scratch = Scratch::new("queue-merged-no-receipt")?;
    let (repo, base, _head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review("bare", &[&format!("**Trace:** commit {base}")]),
    )?;
    let before = read(&file)?;
    let out = scratch.run(&[
        "queue",
        "--accept-merged",
        "atlas",
        "--yes",
        "--lesson",
        LESSON,
    ])?;
    assert_eq!(out.code, 1, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout.contains(&format!(
            "bare: on origin/main (sha {base}) but has no passing receipt"
        )),
        "{}",
        out.stdout
    );
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_sha_on_main_does_not_prove_a_trace_that_names_an_open_pull_request() -> TestResult {
    let scratch = Scratch::new("queue-merged-open-pr")?;
    let (repo, base, _head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review(
            "foreign",
            &[
                &format!("**Run:** outcome passed · sha:{base}"),
                &format!("**Trace:** commit {base} (PR #14)"),
            ],
        ),
    )?;
    let gh = fake_gh_answers(
        &scratch.root.join("gh-open"),
        &[(14, r#"{"state":"OPEN","mergeCommit":null}"#)],
    )?;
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
    assert_eq!(out.code, 1, "{}\n{}", out.stdout, out.stderr);
    assert!(read(&file)?.contains("status::review"), "{}", out.stdout);
    Ok(())
}

#[test]
fn closing_on_merge_ends_the_open_run() -> TestResult {
    let scratch = Scratch::new("queue-merged-ends-run")?;
    let (repo, base, _head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review(
            "landed",
            &[
                &format!("**Run:** started 2026-12-08 09:00 · outcome passed · sha:{base}"),
                &format!("**Trace:** commit {base}"),
            ],
        ),
    )?;
    let out = scratch.run(&[
        "queue",
        "--accept-merged",
        "atlas",
        "--yes",
        "--lesson",
        LESSON,
    ])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains(&format!(
            "**Run:** started 2026-12-08 09:00 · ended 2026-12-09 10:00 · outcome passed · sha:{base}\n"
        )),
        "{text}"
    );
    Ok(())
}
