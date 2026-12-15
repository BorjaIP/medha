use std::fs;

use crate::common::{Scratch, TestResult, note, task};
use crate::queue::{board, commit, fake_gh_answers, git, repo_on_a_branch, review, run_with_path};

fn closed(slug: &str, blocks: &[&str]) -> String {
    task(
        &format!("owner::agent status::done priority::low type::chore slug::{slug}"),
        blocks,
    )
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
