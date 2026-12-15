use crate::common::{Scratch, TestResult, read, task};
use crate::queue::{LESSON, board, git, repo_on_a_branch, repo_with_remote, review};

#[test]
fn accept_merged_fetches_origin_so_a_moved_main_proves_the_task() -> TestResult {
    let scratch = Scratch::new("queue-fetch")?;
    let (repo, base, head) = repo_with_remote(&scratch)?;
    git(&repo, &["push", "-q", "origin", "feat:main"])?;
    git(&repo, &["update-ref", "refs/remotes/origin/main", &base])?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review(
            "pushed",
            &[
                &format!("**Run:** outcome passed · sha:{head}"),
                &format!("**Trace:** commit {head}"),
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
    assert!(out.stdout.contains("pushed: done"), "{}", out.stdout);
    assert!(read(&file)?.contains("status::done"));
    Ok(())
}

#[test]
fn a_fetch_that_fails_is_exit_3_and_names_the_repository() -> TestResult {
    let scratch = Scratch::new("queue-fetch-fail")?;
    let (repo, base, _) = repo_on_a_branch(&scratch)?;
    git(
        &repo,
        &["remote", "add", "origin", "/nonexistent/medha-origin.git"],
    )?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review("landed", &[&format!("**Trace:** commit {base}")]),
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
    assert_eq!(out.code, 3, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("cannot fetch origin of") && out.stderr.contains("work"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&file)?, before, "a failed fetch wrote the ledger");
    Ok(())
}

#[test]
fn accept_merged_closes_an_in_progress_task_only_when_main_holds_its_commit() -> TestResult {
    let scratch = Scratch::new("queue-merged-in-progress")?;
    let (repo, base, head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &[
            task(
                "owner::agent status::in-progress priority::low type::chore slug::claimed",
                &[
                    &format!("**Run:** outcome passed · sha:{base}"),
                    &format!("**Trace:** commit {base}"),
                ],
            ),
            task(
                "owner::agent status::in-progress priority::low type::chore slug::busy",
                &[&format!("**Trace:** commit {head}")],
            ),
        ]
        .concat(),
    )?;
    let out = scratch.run(&[
        "queue",
        "--accept-merged",
        "atlas",
        "--yes",
        "--lesson",
        LESSON,
    ])?;
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (0, "claimed: done\n"),
        "{}",
        out.stderr
    );
    let after = read(&file)?;
    assert!(after.contains("status::done priority::low type::chore slug::claimed"));
    assert!(after.contains("status::in-progress priority::low type::chore slug::busy"));
    Ok(())
}
