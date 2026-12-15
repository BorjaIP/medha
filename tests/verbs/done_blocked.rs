use crate::common::{Scratch, TestResult, note, read, task};
use crate::queue::{LESSON, board, fake_gh_answers, repo_on_a_branch, review, run_with_path};

const AGENT: &str = "owner::agent priority::low type::chore slug::old";

fn merged_answer(oid: &str) -> String {
    format!(r#"{{"state":"MERGED","mergeCommit":{{"oid":"{oid}"}}}}"#)
}

fn blocked(
    scratch: &Scratch,
    repo: &str,
    extra: &[&str],
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let mut blocks = vec![
        "**Title:** Old",
        "**Run:** started 2026-12-08 09:00 · ended 2026-12-08 11:00 · blocked",
        "**Note:** shipped as PR #7, a person closes it",
    ];
    blocks.extend_from_slice(extra);
    let fields = format!("status::blocked {AGENT}");
    scratch.project(
        "atlas",
        &note("atlas", &format!("repo: {repo}\n"), &task(&fields, &blocks)),
    )
}

#[test]
fn a_blocked_task_closes_on_its_merged_pull_request_with_no_receipt() -> TestResult {
    let scratch = Scratch::new("done-merged")?;
    let (repo, base, _head) = repo_on_a_branch(&scratch)?;
    let file = blocked(&scratch, &repo.display().to_string(), &[])?;
    let gh = fake_gh_answers(&scratch.root.join("gh"), &[(7, &merged_answer(&base))])?;
    let plain = run_with_path(&scratch, &gh, &["done", "old", "--project", "atlas"])?;
    assert_eq!(plain.code, 4, "{}", plain.stderr);

    let args = ["done", "old", "--project", "atlas", "--merged", "7"];
    let out = run_with_path(&scratch, &gh, &[&args[..], &["--lesson", LESSON]].concat())?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "old: done (PR #7 merged, receipt none)\n");
    let text = read(&file)?;
    assert!(text.contains("status::done"), "{text}");
    assert!(
        text.contains(&format!("**Trace:** PR #7 merged as {base}")),
        "{text}"
    );
    assert!(
        text.contains("**Run:** started 2026-12-08 09:00 · ended 2026-12-08 11:00 · blocked · receipt none · landed\n"),
        "{text}"
    );
    assert!(read(&scratch.project_dir("atlas").join("notes/lessons.md"))?.contains(LESSON));
    Ok(())
}

#[test]
fn done_merged_refuses_what_gh_cannot_show_merged_on_main_and_named_by_the_task() -> TestResult {
    let scratch = Scratch::new("done-merged-refuse")?;
    let (repo, base, head) = repo_on_a_branch(&scratch)?;
    let file = blocked(
        &scratch,
        &repo.display().to_string(),
        &["**Note:** also PR #8 · PR #9 · PR #10"],
    )?;
    let gh = fake_gh_answers(
        &scratch.root.join("gh"),
        &[
            (7, r#"{"state":"OPEN","mergeCommit":null}"#),
            (8, &merged_answer(&head)),
            (9, &merged_answer(&base)),
            (11, &merged_answer(&base)),
        ],
    )?;
    let before = read(&file)?;
    for (number, why) in [
        ("7", "OPEN"),
        ("8", "not an ancestor of origin/main"),
        ("10", "no pull request"),
        ("11", "do not name PR #11"),
    ] {
        let out = run_with_path(
            &scratch,
            &gh,
            &[
                "done",
                "old",
                "--project",
                "atlas",
                "--merged",
                number,
                "--lesson",
                LESSON,
            ],
        )?;
        assert_eq!(out.code, 6, "PR {number}: {}", out.stderr);
        assert!(out.stderr.contains(why), "PR {number}: {}", out.stderr);
        assert_eq!(read(&file)?, before, "PR {number}");
    }
    Ok(())
}

#[test]
fn merged_cannot_carry_a_receipt_a_run_or_a_force() -> TestResult {
    let scratch = Scratch::new("done-merged-flags")?;
    let file = blocked(&scratch, "/nowhere", &[])?;
    let before = read(&file)?;
    for flag in [
        ["--trace", "x"],
        ["--run", "x"],
        ["--release", "x"],
        ["--reopen", "x"],
    ] {
        let out = scratch.run(&[
            "done",
            "old",
            "--project",
            "atlas",
            "--merged",
            "7",
            flag[0],
            flag[1],
        ])?;
        assert_eq!(out.code, 2, "{flag:?}: {}", out.stderr);
        assert!(
            out.stderr.contains("--merged cannot be combined"),
            "{}",
            out.stderr
        );
    }
    let out = scratch.run(&[
        "done",
        "old",
        "--project",
        "atlas",
        "--merged",
        "7",
        "--force",
    ])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(
        out.stderr.contains("--merged cannot be combined"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&file)?, before);
    Ok(())
}

#[test]
fn release_takes_a_blocked_task_and_a_backlog_task_with_an_open_run() -> TestResult {
    let scratch = Scratch::new("done-release-blocked")?;
    let file = blocked(&scratch, "/nowhere", &[])?;
    let out = scratch.run(&["done", "old", "--project", "atlas", "--release", "freed"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(text.contains("status::backlog"), "{text}");
    assert!(text.contains("**Note:** Released: freed\n"), "{text}");

    let out = scratch.run(&["done", "old", "--project", "atlas", "--release", "again"])?;
    assert_eq!(out.code, 4, "{}", out.stderr);

    let open = format!("status::backlog {AGENT}");
    let file = scratch.project(
        "atlas",
        &note(
            "atlas",
            "",
            &task(
                &open,
                &[
                    "**Title:** Old",
                    "**Run:** started 2026-12-08 09:00 · ended ·",
                ],
            ),
        ),
    )?;
    let out = scratch.run(&["done", "old", "--project", "atlas", "--release", "closed"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains("**Run:** started 2026-12-08 09:00 · ended 2026-12-09 10:00 · released\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn accept_merged_sees_a_blocked_task() -> TestResult {
    let scratch = Scratch::new("queue-merged-blocked")?;
    let (repo, base, _head) = repo_on_a_branch(&scratch)?;
    let blocked = review(
        "stuck",
        &[
            &format!("**Run:** outcome passed · sha:{base}"),
            &format!("**Trace:** commit {base}"),
        ],
    )
    .replace("status::review", "status::blocked");
    let file = board(&scratch, &format!("repo: {}\n", repo.display()), &blocked)?;
    let out = scratch.run(&[
        "queue",
        "--accept-merged",
        "atlas",
        "--yes",
        "--lesson",
        LESSON,
    ])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(read(&file)?.contains("status::done"));
    Ok(())
}

fn noted(scratch: &Scratch, repo: &str, text: &str) -> Result<(), Box<dyn std::error::Error>> {
    let fields = format!("status::blocked {AGENT}");
    let blocks = ["**Title:** Old", &format!("**Note:** {text}")];
    scratch.project(
        "atlas",
        &note("atlas", &format!("repo: {repo}\n"), &task(&fields, &blocks)),
    )?;
    Ok(())
}

#[test]
fn a_hash_mention_names_the_pull_request_it_spells() -> TestResult {
    for (text, number) in [
        ("landed in #7/#9.", "7"),
        ("landed in #7/#9.", "9"),
        ("landed as PR #7", "7"),
        ("see https://github.com/o/r/pull/7", "7"),
    ] {
        let scratch = Scratch::new(&format!("done-merged-hash-{number}-{}", text.len()))?;
        let (repo, base, _head) = repo_on_a_branch(&scratch)?;
        noted(&scratch, &repo.display().to_string(), text)?;
        let answer = merged_answer(&base);
        let gh = fake_gh_answers(&scratch.root.join("gh"), &[(7, &answer), (9, &answer)])?;
        let args = ["done", "old", "--project", "atlas", "--merged", number];
        let out = run_with_path(&scratch, &gh, &[&args[..], &["--lesson", LESSON]].concat())?;
        assert_eq!(out.code, 0, "{text} / {number}: {}", out.stderr);
    }
    Ok(())
}

#[test]
fn a_hash_mention_of_another_number_names_nothing() -> TestResult {
    let scratch = Scratch::new("done-merged-hash-other")?;
    let (repo, base, _head) = repo_on_a_branch(&scratch)?;
    let text = "#70 · #71 · #7x · v#7 · a#7";
    noted(&scratch, &repo.display().to_string(), text)?;
    let gh = fake_gh_answers(&scratch.root.join("gh"), &[(7, &merged_answer(&base))])?;
    let args = ["done", "old", "--project", "atlas", "--merged", "7"];
    let out = run_with_path(&scratch, &gh, &[&args[..], &["--lesson", LESSON]].concat())?;
    assert_eq!(out.code, 6, "{}", out.stderr);
    assert!(out.stderr.contains("do not name PR #7"), "{}", out.stderr);
    Ok(())
}
