use crate::common::{Scratch, TestResult, read};
use crate::queue::{LESSON, board, commit, repo_on_a_branch, review};

#[test]
fn closing_needs_a_trace_a_lesson_and_touches_only_the_slug_named() -> TestResult {
    let scratch = Scratch::new("queue-accept")?;
    let file = board(
        &scratch,
        "",
        &[
            review("one", &["**Title:** one", "**Trace:** commit eee5555"]),
            review(
                "one-two",
                &["**Title:** one two", "**Trace:** commit fff6666"],
            ),
            review("bare", &["**Title:** bare"]),
        ]
        .concat(),
    )?;
    let before = read(&file)?;
    let out = scratch.run(&["queue", "--accept", "atlas", "one"])?;
    assert_eq!(out.code, 9, "{}", out.stderr);
    assert_eq!(read(&file)?, before);
    let out = scratch.run(&["queue", "--accept", "atlas", "bare", "--lesson", LESSON])?;
    assert_eq!(out.code, 5, "{}", out.stderr);

    let out = scratch.run(&["queue", "--accept", "atlas", "one", "--lesson", LESSON])?;
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (0, "one: done\n"),
        "{}",
        out.stderr
    );
    let after = read(&file)?;
    assert!(
        after.contains(
            "- [x] #task owner::agent status::done priority::low type::chore slug::one\n"
        )
    );
    assert!(after.contains("status::review priority::low type::chore slug::one-two"));
    assert!(after.contains("**Trace:** commit eee5555 · lesson: [[notes/lessons#one]]"));
    assert!(
        read(
            &scratch
                .project_dir("atlas")
                .join("notes")
                .join("lessons.md")
        )?
        .ends_with(&format!("- 2026-12-09 · `one` · {LESSON}\n"))
    );
    assert!(
        read(&scratch.project_dir("atlas").join("logs").join("2026-12.md"))?
            .contains("- 2026-12-09 10:00 · done · one")
    );

    let out = scratch.run(&["queue", "--accept", "atlas", "one"])?;
    assert_eq!((out.code, out.stdout.as_str()), (0, "one: already done\n"));
    Ok(())
}

#[test]
fn a_pass_on_an_old_commit_is_stale_until_forced_and_a_pass_with_no_sha_is_not() -> TestResult {
    let scratch = Scratch::new("queue-stale")?;
    let (repo, _, head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &[
            review(
                "judged",
                &[
                    &format!("**Run:** outcome passed · sha:{head}"),
                    "**Trace:** branch feat",
                ],
            ),
            review(
                "unstamped",
                &["**Run:** outcome passed", "**Trace:** branch feat"],
            ),
        ]
        .concat(),
    )?;
    commit(&repo, "three\n")?;

    let out = scratch.run(&["queue", "atlas", "--no-color"])?;
    assert!(out.stdout.contains("atlas      judged"), "{}", out.stdout);
    assert!(out.stdout.contains("[stale]"), "{}", out.stdout);
    assert!(
        out.stdout.contains("inspect · atlas      unstamped"),
        "{}",
        out.stdout
    );

    let out = scratch.run(&["queue", "--accept", "atlas", "judged", "--lesson", LESSON])?;
    assert_eq!(out.code, 6, "{}", out.stderr);
    assert!(out.stderr.contains("[stale]"), "{}", out.stderr);
    let out = scratch.run(&[
        "queue",
        "--accept",
        "atlas",
        "unstamped",
        "--lesson",
        LESSON,
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let out = scratch.run(&[
        "queue", "--accept", "atlas", "judged", "--force", "--lesson", LESSON,
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(read(&file)?.contains("status::done priority::low type::chore slug::judged"));
    Ok(())
}
