use crate::common::{Scratch, TestResult, read};
use crate::queue::{LESSON, board, git, repo_with_remote, run_with_path};

use super::{fake_gh, landed_task, review_json};

#[cfg(unix)]
fn land_against(
    name: &str,
    state: &str,
    mergeable: &str,
    checks: &str,
) -> Result<(u8, String, String, bool), Box<dyn std::error::Error>> {
    let scratch = Scratch::new(name)?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    let full = git(&repo, &["rev-parse", "HEAD"])?;
    board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &[])?;
    let bin = fake_gh(
        &scratch.root.join("bin"),
        &format!(
            "{{\"number\":7,\"baseRefName\":\"main\",\"headRefOid\":\"{full}\",\"mergeable\":\"{mergeable}\",{state}\"statusCheckRollup\":[{checks}]}}"
        ),
    )?;
    let out = run_with_path(
        &scratch,
        &bin,
        &["queue", "--land", "atlas", "--lesson", LESSON],
    )?;
    let land = read(
        &scratch
            .project_dir("atlas")
            .join(".medha")
            .join("land.json"),
    )?;
    Ok((
        u8::try_from(out.code)?,
        out.stderr,
        land,
        bin.join("merged").exists(),
    ))
}

const BEHIND: &str = "\"mergeStateStatus\":\"BEHIND\",";
const GREEN: &str = "{\"name\":\"suite\",\"conclusion\":\"SUCCESS\"}";

#[cfg(unix)]
#[test]
fn a_green_pull_request_behind_main_names_the_command_and_is_not_merged() -> TestResult {
    let (code, stderr, land, merged) =
        land_against("queue-land-behind", BEHIND, "MERGEABLE", GREEN)?;
    assert_eq!(code, 6, "{stderr}");
    assert!(stderr.contains("behind main"), "{stderr}");
    assert!(stderr.contains("`gh pr update-branch 7`"), "{stderr}");
    assert!(stderr.contains("verify it again"), "{stderr}");
    assert!(land.contains("\"verdict\": \"behind\""), "{land}");
    assert!(!merged, "a pull request behind main was merged");
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_clean_or_unstated_merge_state_still_lands() -> TestResult {
    for (name, state) in [
        ("queue-land-clean", "\"mergeStateStatus\":\"CLEAN\","),
        ("queue-land-unstated", ""),
    ] {
        let (code, stderr, land, merged) = land_against(name, state, "MERGEABLE", GREEN)?;
        assert_eq!(code, 0, "{stderr}");
        assert!(land.contains("\"verdict\": \"landed\""), "{land}");
        assert!(merged, "{name} was not merged");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn every_other_refusal_comes_before_behind() -> TestResult {
    for (name, mergeable, checks, verdict) in [
        (
            "queue-land-behind-red",
            "MERGEABLE",
            "{\"name\":\"suite\",\"conclusion\":\"FAILURE\"}",
            "red",
        ),
        (
            "queue-land-behind-conflict",
            "CONFLICTING",
            GREEN,
            "conflict",
        ),
        (
            "queue-land-behind-owner",
            "MERGEABLE",
            "{\"name\":\"owner_merge\",\"status\":\"WAITING\",\"conclusion\":\"\"}",
            "owner",
        ),
        (
            "queue-land-behind-waiting",
            "MERGEABLE",
            "{\"name\":\"suite\",\"status\":\"IN_PROGRESS\",\"conclusion\":\"\"}",
            "waiting",
        ),
    ] {
        let (code, stderr, land, merged) = land_against(name, BEHIND, mergeable, checks)?;
        assert_eq!(code, 6, "{stderr}");
        assert!(
            land.contains(&format!("\"verdict\": \"{verdict}\"")),
            "{land}"
        );
        assert!(!stderr.contains("update-branch"), "{stderr}");
        assert!(!merged, "{name} was merged");
    }
    Ok(())
}
