use crate::common::{Scratch, TestResult, read};
use crate::queue::{LESSON, board, fake_gh_answers, repo_on_a_branch, review, run_with_path};

mod fetch;
mod receipt;

#[test]
fn accept_merged_prints_a_plan_and_closes_only_what_main_holds() -> TestResult {
    let scratch = Scratch::new("queue-merged")?;
    let (repo, base, _head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &[
            review(
                "landed",
                &[
                    &format!("**Run:** outcome passed · sha:{base}"),
                    &format!("**Trace:** commit {base}"),
                ],
            ),
            review("open", &["**Trace:** branch feat"]),
            review(
                "red",
                &[
                    &format!("**Run:** outcome failed · sha:{base}"),
                    &format!("**Trace:** commit {base}"),
                ],
            ),
        ]
        .concat(),
    )?;
    let before = read(&file)?;
    let out = scratch.run(&["queue", "--accept-merged", "atlas", "--yes", "--dry-run"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.contains(&format!("  landed · sha {base}\n")),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout
            .ends_with("nothing written; run again with --yes to close them\n")
    );
    assert!(!out.stdout.contains("open") && !out.stdout.contains("red"));
    assert_eq!(read(&file)?, before);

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
        (0, "landed: done\n"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&file)?.matches("status::review").count(), 2);
    let out = scratch.run(&["queue", "--accept-merged", "atlas", "--yes"])?;
    assert_eq!(out.code, 1);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_merged_pull_request_proves_a_task_whose_squashed_sha_is_no_ancestor() -> TestResult {
    let scratch = Scratch::new("queue-pr-merged")?;
    let (repo, _, head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review(
            "squashed",
            &[
                &format!("**Run:** outcome passed · sha:{head}"),
                &format!("**Trace:** commit {head} (PR #12)"),
            ],
        ),
    )?;
    let gh = fake_gh_answers(
        &scratch.root.join("gh-merged"),
        &[(
            12,
            r#"{"state":"MERGED","mergeCommit":{"oid":"0123456789abcdef0123456789abcdef01234567"}}"#,
        )],
    )?;

    let out = run_with_path(&scratch, &gh, &["queue", "--accept-merged", "atlas"])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout.contains("  squashed · PR #12\n"),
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
    assert!(out.stdout.contains("squashed: done"), "{}", out.stdout);
    let text = read(&file)?;
    assert!(
        text.contains("status::done priority::low type::chore slug::squashed"),
        "{text}"
    );
    assert!(text.contains("notes/lessons#squashed"), "{text}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_merge_the_trace_proves_closes_with_the_trace_as_its_lesson() -> TestResult {
    let scratch = Scratch::new("queue-merged-no-lesson")?;
    let (repo, _, head) = repo_on_a_branch(&scratch)?;
    let trace = format!("commit {head} (PR #7)");
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review(
            "proven",
            &[
                &format!("**Run:** outcome passed · sha:{head}"),
                &format!("**Trace:** {trace}"),
            ],
        ),
    )?;
    let gh = fake_gh_answers(
        &scratch.root.join("gh-merged"),
        &[(
            7,
            r#"{"state":"MERGED","mergeCommit":{"oid":"0123456789abcdef0123456789abcdef01234567"}}"#,
        )],
    )?;

    let out = run_with_path(
        &scratch,
        &gh,
        &["queue", "--accept-merged", "atlas", "--yes"],
    )?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("proven: done"), "{}", out.stdout);
    assert!(read(&file)?.contains("status::done"));
    let lessons = read(&file.with_file_name("notes").join("lessons.md"))?;
    assert!(
        lessons.contains(&format!("`proven` · {trace}\n")),
        "{lessons}"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn an_open_pull_request_and_a_loose_sha_are_refused_with_exit_9() -> TestResult {
    let scratch = Scratch::new("queue-pr-open")?;
    let (repo, base, head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &[
            review("open", &[&format!("**Trace:** commit {head} (PR #13)")]),
            review("loose", &["**Run:** outcome passed · sha:abc1234"]),
            review(
                "landed",
                &[
                    &format!("**Run:** outcome passed · sha:{base}"),
                    &format!("**Trace:** commit {base}"),
                ],
            ),
        ]
        .concat(),
    )?;
    let gh = fake_gh_answers(
        &scratch.root.join("gh-open"),
        &[(13, r#"{"state":"OPEN","mergeCommit":null}"#)],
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
    assert_eq!(out.code, 9, "{}\n{}", out.stdout, out.stderr);
    assert!(
        !out.stderr.contains("refusing: open"),
        "an open pull request is pending, not refused: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("refusing: loose cites sha abc1234"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("sha abc1234: not in this repository"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("nothing was fetched"),
        "the refusal does not say what the fetch did: {}",
        out.stderr
    );
    assert!(out.stdout.contains("landed: done"), "{}", out.stdout);
    let text = read(&file)?;
    assert!(
        text.contains("status::review priority::low type::chore slug::open"),
        "an open pull request was closed: {text}"
    );
    assert_eq!(text.matches("status::review").count(), 2, "{text}");
    assert_eq!(text.matches("status::done").count(), 1, "{text}");
    Ok(())
}
