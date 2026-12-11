//! `medha status --check`: the facts the board cannot read, in one cache file.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use chrono::{Local, SecondsFormat};
use serde_json::{Map, Value, json};

use crate::atomic::write_atomic;
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::index::started_stamp;
use crate::verbs::{
    Ran, frontmatter_value, json_pretty, project_entries, resolve_repo_dir, run_with_timeout,
};

const GH_TIMEOUT: Duration = Duration::from_secs(30);
/// What `gh pr checks` counts as failed, for a check run (conclusion) or a commit status (state).
const FAILED: [&str; 5] = [
    "FAILURE",
    "ERROR",
    "CANCELLED",
    "TIMED_OUT",
    "ACTION_REQUIRED",
];

/// A Run is open until it says `ended <when>`.
fn is_open(run: &str) -> bool {
    !run.split(" · ").any(|part| {
        part.trim()
            .strip_prefix("ended ")
            .is_some_and(|when| when.trim_start().starts_with(|c: char| c.is_ascii_digit()))
    })
}

/// The first `#N` of a Trace; a wiki anchor (`[[lessons#2fa]]`) is not one.
fn pr_in(trace: &str) -> Option<u64> {
    trace.match_indices('#').find_map(|(at, _)| {
        let rest = &trace[at + 1..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let word = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
        if trace[..at].ends_with(word) || rest[end..].starts_with(word) {
            return None;
        }
        rest[..end].parse().ok()
    })
}

/// Failed checks of a PR. The rollup keeps superseded runs, so only the latest of each counts.
fn failing(pr: &Value) -> usize {
    let mut latest: BTreeMap<[&str; 3], (&str, &str)> = BTreeMap::new();
    for check in pr["statusCheckRollup"].as_array().into_iter().flatten() {
        let text = |key: &str| check[key].as_str().unwrap_or("");
        let key = [text("workflowName"), text("name"), text("context")];
        let result = check["conclusion"].as_str().unwrap_or(text("state"));
        let run = latest.entry(key).or_default();
        if text("startedAt") >= run.0 {
            *run = (text("startedAt"), result);
        }
    }
    latest
        .values()
        .filter(|(_, result)| FAILED.contains(result))
        .count()
}

/// Every PR of the project's repository in one call, or why there is none.
fn pull_requests(
    note: &Path,
    doc: &Document,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Vec<Value>, &'static str> {
    let repo = frontmatter_value(doc, "repo")
        .filter(|repo| !repo.is_empty())
        .ok_or("no repo in project.md")?;
    let mut gh = Command::new("gh");
    // gh stops at 30 PRs unless told otherwise.
    gh.args(["pr", "list", "--state", "all", "--limit", "1000", "--json"])
        .arg("number,state,isDraft,mergeable,statusCheckRollup");
    if Path::new(repo).is_absolute() || repo.starts_with(['~', '.']) {
        gh.current_dir(resolve_repo_dir(note, repo, env).ok_or("repo not on this machine")?);
    } else {
        gh.args(["--repo", repo]);
    }
    match run_with_timeout(gh, GH_TIMEOUT, true) {
        Ran::Exited { code: 0, stdout } => {
            serde_json::from_str(&stdout).map_err(|_| "gh unavailable")
        }
        _ => Err("gh unavailable"),
    }
}

fn pr_facts(prs: &Result<Vec<Value>, &'static str>, number: u64) -> Result<Value, String> {
    let pr = prs
        .as_ref()
        .map_err(|reason| (*reason).to_owned())?
        .iter()
        .find(|pr| pr["number"] == number)
        .ok_or_else(|| format!("PR #{number} not found"))?;
    Ok(json!({
        "number": number,
        "state": pr["state"],
        "draft": pr["isDraft"],
        "failing": failing(pr),
    }))
}

/// Regenerate `<vault>/medha/.board.json` whole.
///
/// # Errors
/// An unlistable vault or a failed write; GitHub being down is a `reason` in the file instead.
pub(super) fn write(
    vault: &Path,
    stale_after: u32,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), MedhaError> {
    // Taken before any note is read: a note written later must look newer than the cache.
    let now = clock.now();
    let generated = now
        .and_local_timezone(Local)
        .earliest()
        .map_or_else(|| now.and_utc(), |at| at.to_utc())
        .to_rfc3339_opts(SecondsFormat::Millis, true);
    let mut projects = Map::new();
    for (name, note) in project_entries(vault)? {
        let Ok(doc) = Document::read_file(&note) else {
            continue;
        };
        let mut prs = None;
        let mut tasks = Map::new();
        for task in doc.tasks() {
            let (Some(slug), Some(status)) = (task.slug(), task.status()) else {
                continue;
            };
            let minutes = task
                .last_block(&BlockKind::Run)
                .filter(|run| status != "done" && is_open(&run.value))
                .and_then(|run| started_stamp(&run.value))
                .map(|(_, started)| (now - started).num_minutes());
            if minutes.is_none() && status != "review" {
                continue;
            }
            let mut facts = json!({
                "claim_hours": minutes.map(|m| (m as f64 / 6.0).round() / 10.0),
                "stale": minutes.is_some_and(|m| m > i64::from(stale_after) * 60),
                "pr": null,
            });
            if status == "review" {
                let found = task
                    .last_block(&BlockKind::Trace)
                    .and_then(|trace| pr_in(&trace.value))
                    .ok_or_else(|| "no PR in trace".to_owned())
                    .and_then(|number| {
                        let prs = prs.get_or_insert_with(|| pull_requests(&note, &doc, env));
                        pr_facts(prs, number)
                    });
                match found {
                    Ok(pr) => facts["pr"] = pr,
                    Err(reason) => facts["reason"] = json!(reason),
                }
            }
            tasks.insert(slug.to_owned(), facts);
        }
        projects.insert(name, json!({ "tasks": tasks }));
    }
    let cache = json_pretty(&json!({ "generated": generated, "projects": projects }));
    write_atomic(&vault.join("medha").join(".board.json"), cache.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{failing, is_open, pr_in};
    use serde_json::json;

    #[test]
    fn a_run_closes_on_a_date_or_a_bare_time() {
        assert!(is_open("started 2026-12-10 02:10 · ended · branch main"));
        assert!(!is_open(
            "started 2026-12-10 02:10 · ended 2026-12-10 03:00"
        ));
        assert!(!is_open(
            "started 2026-12-11 01:33 · ended 01:56 · outcome passed"
        ));
    }

    #[test]
    fn a_trace_names_a_pr_but_not_an_anchor() {
        assert_eq!(pr_in("commits a1b · PR [#77](https://x/pull/77)"), Some(77));
        assert_eq!(
            pr_in("[[notes/lessons#2]] · [[a#2fa]] · #12 docs"),
            Some(12)
        );
        assert_eq!(pr_in("lesson: [[notes/lessons#some-slug]]"), None);
    }

    #[test]
    fn a_check_that_went_green_on_a_later_run_is_not_failing() {
        let run = |name: &str, at: &str, result: &str| json!({"workflowName": "w", "name": name, "startedAt": at, "conclusion": result});
        let pr = json!({"statusCheckRollup": [
            run("template", "2026-12-10T12:24:37Z", "SUCCESS"),
            run("template", "2026-12-10T12:24:09Z", "FAILURE"),
            run("suite", "2026-12-10T12:24:09Z", "FAILURE"),
            {"context": "ci/legacy", "state": "ERROR"},
            {"context": "ci/other", "state": "PENDING"},
        ]});
        assert_eq!(failing(&pr), 2);
        assert_eq!(failing(&json!({"statusCheckRollup": null})), 0);
    }
}
