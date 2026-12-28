use crate::common::{Scratch, TestResult, read};
use crate::queue::{LESSON, board, git, repo_with_remote, run_with_path};

use super::{fake_gh, landed_task, review_json};

#[cfg(unix)]
#[test]
fn a_lesson_the_close_would_refuse_stops_the_land_before_the_merge() -> TestResult {
    let scratch = Scratch::new("queue-land-lesson")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    let full = git(&repo, &["rev-parse", "HEAD"])?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &[])?;
    let bin = fake_gh(
        &scratch.root.join("bin"),
        &format!(
            "{{\"number\":7,\"baseRefName\":\"main\",\"headRefOid\":\"{full}\",\"mergeable\":\"MERGEABLE\",\"statusCheckRollup\":[]}}"
        ),
    )?;
    let before = read(&file)?;

    for (lesson, complaint) in [
        ("feat(run): add a runner", "is only a commit subject"),
        ("Ready.", "restates the title of ready"),
    ] {
        let out = run_with_path(
            &scratch,
            &bin,
            &["queue", "--land", "atlas", "--lesson", lesson],
        )?;
        assert_eq!(out.code, 9, "{}\n{}", out.stdout, out.stderr);
        assert!(out.stderr.contains(complaint), "{}", out.stderr);
        assert!(!bin.join("merged").exists(), "merged with '{lesson}'");
        assert_eq!(read(&file)?, before, "a refusal wrote the ledger");
    }

    let out = run_with_path(
        &scratch,
        &bin,
        &["queue", "--land", "atlas", "--lesson", LESSON],
    )?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(bin.join("merged").exists(), "a sentence did not land");
    assert!(read(&file)?.contains("status::done"), "it did not close");
    Ok(())
}
