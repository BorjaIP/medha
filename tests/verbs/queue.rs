use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::{Scratch, TestResult, collect, note, read, task};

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
    let (repo, base, head) = repo_on_a_branch(&scratch)?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &[
            review("landed", &[&format!("**Trace:** commit {base}")]),
            review("open", &[&format!("**Trace:** commit {head}")]),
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
