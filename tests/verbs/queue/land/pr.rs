use crate::common::{Scratch, TestResult, read};
use crate::queue::{LESSON, board, git, repo_with_remote, run_with_path};

use super::{fake_gh, landed_task, review_json};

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

#[cfg(unix)]
#[test]
fn a_check_waiting_on_its_reviewer_is_a_wait_for_the_owner_not_a_running_check() -> TestResult {
    let scratch = Scratch::new("queue-land-owner")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    let full = git(&repo, &["rev-parse", "HEAD"])?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &[])?;
    let bin = fake_gh(
        &scratch.root.join("owner-bin"),
        &format!(
            "{{\"number\":7,\"baseRefName\":\"main\",\"headRefOid\":\"{full}\",\"mergeable\":\"MERGEABLE\",\"statusCheckRollup\":[{{\"name\":\"suite\",\"status\":\"COMPLETED\",\"conclusion\":\"SUCCESS\"}},{{\"name\":\"owner_merge\",\"status\":\"WAITING\",\"conclusion\":\"\"}}]}}"
        ),
    )?;
    let started = std::time::Instant::now();
    let out = run_with_path(
        &scratch,
        &bin,
        &[
            "queue", "--land", "atlas", "--poll", "20", "--lesson", LESSON,
        ],
    )?;
    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr
            .contains("the pull request waits for its owner (owner_merge)"),
        "{}",
        out.stderr
    );
    assert!(
        started.elapsed().as_secs() < 15,
        "it polled a check only a person can release"
    );
    assert!(!bin.join("merged").exists(), "it merged past the owner");
    assert!(
        read(&file)?.contains("status::review"),
        "a refusal closed it"
    );
    Ok(())
}
