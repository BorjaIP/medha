use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::{Out, Scratch, TestResult, collect, note, read, task};

const LESSON: &str = "Read the evidence before closing.";

fn review(slug: &str, blocks: &[&str]) -> String {
    task(
        &format!("owner::agent status::review priority::low type::chore slug::{slug}"),
        blocks,
    )
}

fn closed(slug: &str, blocks: &[&str]) -> String {
    task(
        &format!("owner::agent status::done priority::low type::chore slug::{slug}"),
        blocks,
    )
}

fn board(
    scratch: &Scratch,
    repo: &str,
    tasks: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    scratch.project("atlas", &note("atlas", repo, tasks))
}

fn git(repo: &Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let out = collect(
        Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null"),
    )?;
    assert_eq!(out.code, 0, "git {args:?}: {}", out.stderr);
    Ok(out.stdout.trim().to_owned())
}

fn commit(repo: &Path, text: &str) -> Result<String, Box<dyn std::error::Error>> {
    fs::write(repo.join("a.txt"), text)?;
    git(repo, &["add", "-A"])?;
    git(repo, &["commit", "-q", "-m", text])?;
    git(repo, &["rev-parse", "--short", "HEAD"])
}

fn repo_on_a_branch(
    scratch: &Scratch,
) -> Result<(PathBuf, String, String), Box<dyn std::error::Error>> {
    let repo = scratch.root.join("work");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "trunk"])?;
    let base = commit(&repo, "one\n")?;
    git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"])?;
    git(&repo, &["checkout", "-q", "-b", "feat"])?;
    let head = commit(&repo, "two\n")?;
    Ok((repo, base, head))
}

#[test]
fn a_closed_task_says_whether_its_commit_is_on_main() -> TestResult {
    let scratch = Scratch::new("queue-landed")?;
    let (repo, base, head) = repo_on_a_branch(&scratch)?;
    board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &[
            review("waiting", &["**Trace:** t"]),
            closed(
                "merged",
                &[&format!("**Run:** outcome passed · sha:{base}")],
            ),
            closed("open", &[&format!("**Run:** outcome passed · sha:{head}")]),
            closed("bare", &["**Trace:** branch feat"]),
            task(
                "owner::me status::done priority::low type::chore slug::mine",
                &[],
            ),
        ]
        .concat(),
    )?;
    let out = scratch.run(&["queue", "atlas", "--no-color"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let closed = format!(
        "\nclosed\n  atlas · merged · landed · sha {base}\n  atlas · open · pending · sha {head}\n  atlas · bare · pending · no sha\n"
    );
    assert!(
        out.stdout.ends_with(&closed),
        "expected {closed:?} at the end of {}",
        out.stdout
    );
    assert!(!out.stdout.contains("mine"), "{}", out.stdout);
    Ok(())
}

#[test]
fn without_origin_main_a_closed_task_reads_unknown_and_the_queue_still_runs() -> TestResult {
    let scratch = Scratch::new("queue-unknown")?;
    let repo = scratch.root.join("noremote");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "trunk"])?;
    let base = commit(&repo, "one\n")?;
    board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &closed("alone", &[&format!("**Run:** outcome passed · sha:{base}")]),
    )?;
    let out = scratch.run(&["queue", "atlas", "--no-color"])?;
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert!(
        out.stdout
            .ends_with("\nclosed\n  atlas · alone · unknown · no origin/main\n"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn the_queue_lists_failures_first_and_says_so_when_it_is_empty() -> TestResult {
    let scratch = Scratch::new("queue-list")?;
    board(
        &scratch,
        "",
        &[
            review("a-passed", &["**Run:** outcome passed", "**Trace:** t1"]),
            review("b-silent", &["**Trace:** t2"]),
            review("c-failed", &["**Run:** outcome failed", "**Trace:** t3"]),
        ]
        .concat(),
    )?;
    let out = scratch.run(&["queue", "atlas", "--no-color"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let slugs: Vec<&str> = out
        .stdout
        .lines()
        .filter_map(|line| line.strip_prefix("atlas "))
        .filter_map(|rest| rest.split_whitespace().next())
        .collect();
    assert_eq!(slugs, ["c-failed", "b-silent", "a-passed"]);
    assert!(out.stdout.ends_with("\n3 waiting\n"), "{}", out.stdout);

    let empty = Scratch::new("queue-empty")?;
    empty.project(
        "atlas",
        &note(
            "atlas",
            "",
            &task("owner::agent status::backlog slug::later", &[]),
        ),
    )?;
    let out = empty.run(&["queue"])?;
    assert_eq!((out.code, out.stdout.as_str()), (1, "nothing to review\n"));
    Ok(())
}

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

#[test]
fn accept_merged_prints_a_plan_and_closes_only_what_main_holds() -> TestResult {
    let scratch = Scratch::new("queue-merged")?;
    let (repo, base, _head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &[
            review("landed", &[&format!("**Trace:** commit {base}")]),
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
fn fake_gh_answers(
    dir: &Path,
    answers: &[(u64, &str)],
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(dir)?;
    let mut arms = String::new();
    for (number, body) in answers {
        fs::write(dir.join(format!("{number}.json")), body)?;
        arms.push_str(&format!(
            "  {number}) cat \"$(dirname \"$0\")/{number}.json\" ;;\n"
        ));
    }
    let script = dir.join("gh");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$3\" in\n{arms}  *) echo \"no pull request\" >&2; exit 1 ;;\nesac\n"
        ),
    )?;
    let mut mode = fs::metadata(&script)?.permissions();
    mode.set_mode(0o755);
    fs::set_permissions(&script, mode)?;
    Ok(dir.to_path_buf())
}

#[cfg(unix)]
#[test]
fn a_merged_pull_request_proves_a_task_whose_squashed_sha_is_no_ancestor() -> TestResult {
    let scratch = Scratch::new("queue-pr-merged")?;
    let (repo, _, head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review("squashed", &[&format!("**Trace:** commit {head} (PR #12)")]),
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
        &review("proven", &[&format!("**Trace:** {trace}")]),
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
            review("landed", &[&format!("**Trace:** commit {base}")]),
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

#[test]
fn accept_merged_fetches_origin_so_a_moved_main_proves_the_task() -> TestResult {
    let scratch = Scratch::new("queue-fetch")?;
    let (repo, base, head) = repo_with_remote(&scratch)?;
    git(&repo, &["push", "-q", "origin", "feat:main"])?;
    git(&repo, &["update-ref", "refs/remotes/origin/main", &base])?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review("pushed", &[&format!("**Trace:** commit {head}")]),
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

#[cfg(unix)]
#[test]
fn a_done_task_citing_a_merged_pull_request_reads_landed_in_the_closed_section() -> TestResult {
    let scratch = Scratch::new("queue-closed-pr")?;
    let (repo, _, head) = repo_on_a_branch(&scratch)?;
    board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &closed(
            "squashed",
            &[&format!("**Trace:** {head} (squash de PR #21)")],
        ),
    )?;
    let gh = fake_gh_answers(
        &scratch.root.join("gh-closed"),
        &[(21, r#"{"state":"MERGED","mergeCommit":null}"#)],
    )?;

    let out = run_with_path(&scratch, &gh, &["queue", "atlas", "--no-color"])?;
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert!(
        out.stdout
            .ends_with("\nclosed\n  atlas · squashed · landed · PR #21\n"),
        "{}",
        out.stdout
    );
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
                &[&format!("**Trace:** commit {base}")],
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

#[test]
fn back_records_the_dead_end_once_and_names_a_task_not_in_review() -> TestResult {
    let scratch = Scratch::new("queue-back")?;
    let file = board(
        &scratch,
        "",
        &review(
            "again",
            &[
                "**Run:** started 2026-12-07 10:00 · outcome failed",
                "**Trace:** commit abc1234 (PR #1)",
            ],
        ),
    )?;
    let out = scratch.run(&["queue", "--back", "atlas", "again", "deleted the test"])?;
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (0, "again: back to in-progress (deleted the test)\n"),
        "{}",
        out.stderr
    );
    let after = read(&file)?;
    assert!(after.contains("status::in-progress"));
    assert!(after.contains("outcome failed · back: deleted the test\n"));
    assert!(after.contains("  **Rejected:** 1 · commit abc1234 (PR #1) · deleted the test\n"));

    fs::write(
        &file,
        after.replace("status::in-progress", "status::review"),
    )?;
    let again = scratch.run(&["queue", "--back", "atlas", "again", "deleted the test"])?;
    assert!(
        again.stdout.ends_with(" · already in the rejected list\n"),
        "{}",
        again.stdout
    );
    assert_eq!(read(&file)?.matches("**Rejected:**").count(), 1);

    let out = scratch.run(&["queue", "--back", "atlas", "ghost", "why"])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    Ok(())
}

#[test]
fn the_digest_groups_the_queue_names_a_waiver_and_a_stopped_round() -> TestResult {
    let scratch = Scratch::new("queue-digest")?;
    board(
        &scratch,
        "",
        &[
            review(
                "red",
                &[
                    "**Run:** verified 2026-12-08 10:00 · outcome failed",
                    "**Trace:** t",
                ],
            ),
            review(
                "waived",
                &[
                    "**Baseline:** waived · no acceptance command · 2026-12-09 09:00",
                    "**Trace:** t",
                ],
            ),
        ]
        .concat(),
    )?;
    let dir = scratch.project_dir("atlas");
    fs::create_dir_all(dir.join(".medha"))?;
    fs::write(
        dir.join(".medha").join("loop-log.md"),
        "**Round:** 1 · started 2026-12-09 08:00\n",
    )?;
    fs::write(
        dir.join("loop.md"),
        "**Stop:** budget-tokens · 2026-12-09 09:30 · 1000/1000\n",
    )?;
    let out = scratch.run(&["queue", "--digest"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "atlas: 2\n1) failed/stale\n   - red · 1d · failed\n3) needs eyes\n   - waived · unknown · no verdict · waived: no acceptance command\nrounds out of budget\n   - atlas · stop budget-tokens · 1000/1000\n"
    );
    Ok(())
}

#[test]
fn weekly_lists_this_weeks_lessons_the_unruled_older_ones_and_the_blind_spots() -> TestResult {
    let scratch = Scratch::new("queue-weekly")?;
    board(&scratch, "", "")?;
    let dir = scratch.project_dir("atlas");
    fs::create_dir_all(dir.join("notes"))?;
    fs::create_dir_all(dir.join("docs"))?;
    fs::create_dir_all(dir.join(".medha"))?;
    fs::write(
        dir.join("notes").join("lessons.md"),
        "# Lessons\n\n- 2026-12-08 · `new` · Fresh lesson,\n  wrapped by hand.\n\
         - 2026-11-01 · `ruled` · Always name the exit code in a test.\n\
         - 2026-11-02 · `loose` · Never trust a green suite alone.\n",
    )?;
    fs::write(
        dir.join("docs").join("rules.md"),
        "Rule: always name the exit code in a test, every time.\n",
    )?;
    fs::write(
        dir.join("loop.md"),
        "---\nproject: atlas\nkpi: \"cargo test --direction up\"\n---\n\n# Loop\n\n\
         - blind:: speed hides the tests that were never written\n",
    )?;
    fs::write(
        dir.join(".medha").join("loop-log.md"),
        "**Round:** 1 · started 2026-12-08 09:00 · kpi 5\n\
         **Round-end:** 1 · ended 2026-12-08 10:00 · kpi 7 · delta +2\n",
    )?;
    let out = scratch.run(&["queue", "--weekly"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "2026-12-08 · new · Fresh lesson, wrapped by hand.\ncandidates for a rule:\n2026-11-02 · loose · Never trust a green suite alone.\natlas: kpi cargo test: 7 · blind: speed hides the tests that were never written\n"
    );
    Ok(())
}

#[test]
fn modes_and_their_flags_cannot_be_mixed() -> TestResult {
    let scratch = Scratch::new("queue-usage")?;
    board(&scratch, "", "")?;
    for args in [
        &["queue", "--digest", "--weekly"][..],
        &["queue", "--force", "atlas"],
        &["queue", "--lesson", "x", "atlas"],
        &["queue", "--accept", "atlas"],
        &["queue", "--back", "atlas", "slug"],
        &["queue", "a", "b"],
    ] {
        assert_eq!(scratch.run(args)?.code, 2, "{args:?}");
    }
    Ok(())
}

fn policy(scratch: &Scratch, lines: &str) -> Result<(), Box<dyn std::error::Error>> {
    let path = scratch.root.join("config").join("medha").join("config.md");
    let mut text = read(&path)?;
    text.push_str(lines);
    fs::write(path, text)?;
    Ok(())
}

/// `review.json` beside the work: the verdict the score reads.
fn review_json(
    repo: &Path,
    sha: &str,
    verdict: &str,
    severities: &[&str],
) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(repo.join(".medha"))?;
    let findings: Vec<String> = severities
        .iter()
        .map(|severity| {
            format!(
                "{{\"file\":\"src/x.rs\",\"line\":1,\"severity\":\"{severity}\",\"what\":\"w\",\"fix\":\"f\"}}"
            )
        })
        .collect();
    fs::write(
        repo.join(".medha").join("review.json"),
        format!(
            "{{\"sha\":\"{sha}\",\"verdict\":\"{verdict}\",\"solves\":\"s\",\"findings\":[{}],\"risk\":\"none\"}}",
            findings.join(",")
        ),
    )?;
    Ok(())
}

/// A repo whose `origin` is a bare repository, so `git push` has somewhere to go.
fn repo_with_remote(
    scratch: &Scratch,
) -> Result<(PathBuf, String, String), Box<dyn std::error::Error>> {
    let remote = scratch.root.join("origin.git");
    git(
        &scratch.root,
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            remote.to_str().ok_or("remote path")?,
        ],
    )?;
    let repo = scratch.root.join("work");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    let base = commit(&repo, "one\n")?;
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            remote.to_str().ok_or("remote path")?,
        ],
    )?;
    git(&repo, &["push", "-q", "-u", "origin", "main"])?;
    git(&repo, &["checkout", "-q", "-b", "feat"])?;
    let head = commit(&repo, "two\n")?;
    Ok((repo, base, head))
}

fn landed_task(head: &str) -> String {
    review(
        "ready",
        &[
            "**Title:** ready",
            &format!(
                "**Run:** verified 2026-12-09 10:00 · outcome passed · sha:{head} · diff:+1/-0,1f · confidence 100"
            ),
            &format!("**Trace:** commit {head}"),
        ],
    )
}

#[test]
fn a_score_below_the_threshold_is_refused_with_the_signals_that_cost_it() -> TestResult {
    let scratch = Scratch::new("queue-land-low")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    policy(&scratch, "land.transport: push\n")?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &["high", "high"])?;
    let before = read(&file)?;

    let out = scratch.run(&["queue", "--land", "atlas", "--lesson", LESSON])?;
    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("scores 70 below land.threshold 80"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("2 high finding -30"), "{}", out.stderr);
    assert_eq!(read(&file)?, before, "a refusal wrote the ledger");
    assert_eq!(
        git(&repo, &["rev-parse", "origin/main"])?,
        git(&repo, &["rev-parse", &format!("{head}^")])?,
        "a refusal pushed"
    );
    Ok(())
}

#[test]
fn a_score_at_the_threshold_lands_through_push_and_closes_through_accept() -> TestResult {
    let scratch = Scratch::new("queue-land-push")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    policy(&scratch, "land.transport: push\nland.threshold: 80\n")?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &["high", "medium"])?;

    let out = scratch.run(&["queue", "--land", "atlas", "ready", "--lesson", LESSON])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("ready: landed through push · confidence 80"),
        "{}",
        out.stdout
    );
    assert!(out.stdout.contains("ready: done"), "{}", out.stdout);
    assert_eq!(
        git(&repo, &["rev-parse", "origin/main"])?,
        git(&repo, &["rev-parse", "HEAD"])?,
        "main did not move"
    );
    let text = read(&file)?;
    assert!(text.contains("status::done"), "{text}");
    assert!(
        text.contains(&format!("commit {head}")),
        "the trace lost the merge sha: {text}"
    );
    assert!(text.contains("notes/lessons#ready"), "{text}");
    assert!(
        read(&scratch.project_dir("atlas").join("logs").join("2026-12.md"))?
            .contains("· done · ready"),
        "no done event"
    );
    Ok(())
}

#[test]
fn the_none_transport_prints_the_score_and_closes_only_what_main_already_holds() -> TestResult {
    let scratch = Scratch::new("queue-land-none")?;
    let (repo, base, head) = repo_with_remote(&scratch)?;
    policy(&scratch, "land.transport: none\n")?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &[
            landed_task(&head),
            review(
                "merged",
                &[
                    "**Title:** merged",
                    &format!("**Run:** verified 2026-12-09 10:00 · outcome passed · sha:{head} · diff:+1/-0,1f · confidence 90"),
                    &format!("**Trace:** commit {base}"),
                ],
            ),
        ]
        .concat(),
    )?;
    review_json(&repo, &head, "pass", &[])?;

    let out = scratch.run(&["queue", "--land", "atlas", "ready"])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("ready: confidence 100 · transport none left it in review"),
        "{}",
        out.stdout
    );
    assert!(read(&file)?.contains("status::review"), "none closed it");

    let out = scratch.run(&["queue", "--land", "atlas", "merged", "--lesson", LESSON])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("merged: done"), "{}", out.stdout);
    assert_eq!(read(&file)?.matches("status::review").count(), 1);
    Ok(())
}

#[cfg(unix)]
fn fake_gh(dir: &Path, view: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(dir)?;
    fs::write(dir.join("view.json"), view)?;
    let script = dir.join("gh");
    fs::write(
        &script,
        "#!/bin/sh\ncase \"$1 $2\" in\n  \"pr view\") cat \"$(dirname \"$0\")/view.json\" ;;\n  \"pr merge\") echo \"$*\" > \"$(dirname \"$0\")/merged\" ;;\n  *) echo \"unexpected: $*\" >&2; exit 1 ;;\nesac\n",
    )?;
    let mut mode = fs::metadata(&script)?.permissions();
    mode.set_mode(0o755);
    fs::set_permissions(&script, mode)?;
    Ok(dir.to_path_buf())
}

#[cfg(unix)]
fn run_with_path(
    scratch: &Scratch,
    bin: &Path,
    args: &[&str],
) -> Result<Out, Box<dyn std::error::Error>> {
    let path = std::env::var("PATH").unwrap_or_default();
    let mut cmd = scratch.cmd(args);
    cmd.env("PATH", format!("{}:{path}", bin.display()));
    collect(&mut cmd)
}

#[cfg(unix)]
#[test]
fn a_pull_request_lands_only_when_its_head_is_the_judged_sha_and_no_check_is_red() -> TestResult {
    let scratch = Scratch::new("queue-land-pr")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    let full = git(&repo, &["rev-parse", "HEAD"])?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &[])?;

    let red = fake_gh(
        &scratch.root.join("red-bin"),
        &format!(
            "{{\"number\":7,\"baseRefName\":\"main\",\"headRefOid\":\"{full}\",\"mergeable\":\"MERGEABLE\",\"statusCheckRollup\":[{{\"conclusion\":\"FAILURE\"}}]}}"
        ),
    )?;
    let out = run_with_path(
        &scratch,
        &red,
        &["queue", "--land", "atlas", "--lesson", LESSON],
    )?;
    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr
            .contains("the pull request checks are red (FAILURE)"),
        "{}",
        out.stderr
    );
    assert!(
        !red.join("merged").exists(),
        "a red pull request was merged"
    );
    assert!(
        read(&file)?.contains("status::review"),
        "a refusal closed it"
    );

    let other = fake_gh(
        &scratch.root.join("other-bin"),
        &format!(
            "{{\"number\":7,\"baseRefName\":\"main\",\"headRefOid\":\"{}\",\"mergeable\":\"MERGEABLE\",\"statusCheckRollup\":[]}}",
            "f".repeat(40)
        ),
    )?;
    let out = run_with_path(
        &scratch,
        &other,
        &["queue", "--land", "atlas", "--lesson", LESSON],
    )?;
    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr
            .contains("the pull request head is not the judged sha"),
        "{}",
        out.stderr
    );
    assert!(
        !other.join("merged").exists(),
        "the wrong commit was merged"
    );

    let clean = fake_gh(
        &scratch.root.join("clean-bin"),
        &format!(
            "{{\"number\":7,\"baseRefName\":\"main\",\"headRefOid\":\"{full}\",\"mergeable\":\"MERGEABLE\",\"statusCheckRollup\":[{{\"conclusion\":\"SUCCESS\"}}]}}"
        ),
    )?;
    let out = run_with_path(
        &scratch,
        &clean,
        &["queue", "--land", "atlas", "--lesson", LESSON],
    )?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("ready: landed through pr · confidence 100"),
        "{}",
        out.stdout
    );
    assert_eq!(
        read(&clean.join("merged"))?.trim(),
        format!("pr merge 7 --squash --delete-branch --match-head-commit {full}"),
    );
    assert!(read(&file)?.contains("status::done"), "it did not close");
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_pull_request_against_another_base_is_not_merged() -> TestResult {
    let scratch = Scratch::new("queue-land-base")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    let full = git(&repo, &["rev-parse", "HEAD"])?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &[])?;
    for base in ["\"baseRefName\":\"release\",", ""] {
        let bin = fake_gh(
            &scratch.root.join("base-bin"),
            &format!(
                "{{\"number\":7,{base}\"headRefOid\":\"{full}\",\"mergeable\":\"MERGEABLE\",\"statusCheckRollup\":[]}}"
            ),
        )?;
        let out = run_with_path(
            &scratch,
            &bin,
            &["queue", "--land", "atlas", "--lesson", LESSON],
        )?;
        assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
        assert!(out.stderr.contains("not main"), "{}", out.stderr);
        assert!(!bin.join("merged").exists(), "merged into another base");
        assert!(
            read(&file)?.contains("status::review"),
            "a refusal closed it"
        );
    }
    Ok(())
}

#[test]
fn land_refuses_a_threshold_or_transport_it_cannot_read() -> TestResult {
    let scratch = Scratch::new("queue-land-config")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    for line in ["land.threshold: 101\n", "land.transport: pigeon\n"] {
        policy(&scratch, line)?;
        let out = scratch.run(&["queue", "--land", "atlas", "--lesson", LESSON])?;
        assert_eq!(out.code, 2, "{line}: {}", out.stderr);
    }
    Ok(())
}

#[test]
fn push_refuses_a_tracked_change_and_a_head_that_moved_past_the_receipt() -> TestResult {
    let scratch = Scratch::new("queue-land-dirty")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    policy(&scratch, "land.transport: push\n")?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &[])?;

    fs::write(repo.join("a.txt"), "uncommitted\n")?;
    let out = scratch.run(&["queue", "--land", "atlas", "--lesson", LESSON])?;
    assert_eq!(out.code, 1, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("the tree has uncommitted changes"),
        "{}",
        out.stderr
    );
    assert!(
        read(&file)?.contains("status::review"),
        "a refusal closed it"
    );

    git(&repo, &["checkout", "-q", "--", "a.txt"])?;
    commit(&repo, "three\n")?;
    let out = scratch.run(&["queue", "--land", "atlas", "--lesson", LESSON])?;
    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("the verdict is stale"),
        "{}",
        out.stderr
    );
    assert!(
        read(&file)?.contains("status::review"),
        "a stale pass landed"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_check_still_running_is_not_a_green_check() -> TestResult {
    let scratch = Scratch::new("queue-land-pending")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    let full = git(&repo, &["rev-parse", "HEAD"])?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &[])?;

    let pending = fake_gh(
        &scratch.root.join("pending-bin"),
        &format!(
            "{{\"number\":7,\"baseRefName\":\"main\",\"headRefOid\":\"{full}\",\"mergeable\":\"MERGEABLE\",\"statusCheckRollup\":[{{\"name\":\"suite\",\"conclusion\":\"\"}},{{\"context\":\"legacy/ci\",\"state\":\"PENDING\"}}]}}"
        ),
    )?;
    let out = run_with_path(
        &scratch,
        &pending,
        &["queue", "--land", "atlas", "--lesson", LESSON],
    )?;
    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr
            .contains("the pull request checks are still running (suite, legacy/ci)"),
        "{}",
        out.stderr
    );
    assert!(
        !pending.join("merged").exists(),
        "merged on a pending check"
    );
    let land = read(
        &scratch
            .project_dir("atlas")
            .join(".medha")
            .join("land.json"),
    )?;
    assert!(land.contains("\"verdict\": \"waiting\""), "{land}");
    assert!(land.contains("\"task\": \"ready\""), "{land}");
    assert!(land.contains("\"schemaVersion\": 1"), "{land}");
    let _ = file;
    Ok(())
}
