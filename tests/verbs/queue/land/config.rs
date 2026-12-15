use std::fs;

use crate::common::{Scratch, TestResult, read};
use crate::queue::{LESSON, board, commit, git, repo_with_remote, run_with_path};

use super::{fake_gh, landed_task, policy, review_json};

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
