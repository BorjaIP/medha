use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::clock::Clock;
use crate::verbs::one_line;

use super::model::Row;

/// `git -C <dir> <args>`: stdout when it succeeds, its stderr when it does not.
pub(super) fn git_here(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("cannot run git: {err}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout)
            .trim_end_matches(['\r', '\n'])
            .to_owned())
    } else {
        let err = one_line(&String::from_utf8_lossy(&out.stderr), true);
        Err(if err.is_empty() {
            format!("git {} failed", args.join(" "))
        } else {
            err
        })
    }
}

/// The pull request of the branch checked out in `dir`, as `gh` sees it.
pub(super) fn gh_view(dir: &Path) -> Result<Value, (u8, String)> {
    let out = Command::new("gh")
        .args([
            "pr",
            "view",
            "--json",
            "number,baseRefName,headRefOid,mergeable,statusCheckRollup",
        ])
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| (6, format!("cannot run gh: {err}")))?;
    if !out.status.success() {
        return Err((6, one_line(&String::from_utf8_lossy(&out.stderr), true)));
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|err| (6, format!("gh pr view answered nothing usable: {err}")))
}

/// What a single entry of `statusCheckRollup` says.
#[derive(PartialEq, Eq, Debug)]
pub(super) enum Check {
    Green,
    Red,
    /// Queued, in progress or expected: not green, so not landable.
    Pending,
}

/// A check run carries `conclusion`; a legacy commit status carries `state`. An entry with
/// neither, or with a conclusion GitHub has not filled in yet, is still running.
pub(super) fn check_state(check: &Value) -> (String, Check) {
    let verdict = check
        .get("conclusion")
        .and_then(Value::as_str)
        .or_else(|| check.get("state").and_then(Value::as_str))
        .unwrap_or("");
    let name = check
        .get("name")
        .or_else(|| check.get("context"))
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .unwrap_or(verdict)
        .to_owned();
    let state = match verdict {
        "SUCCESS" | "NEUTRAL" | "SKIPPED" => Check::Green,
        "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => {
            Check::Red
        }
        _ => Check::Pending,
    };
    (name, state)
}

/// What a land attempt decided, written every time so a reader can say why a task in review is
/// still there, and in what order the attempts happened.
pub(super) fn record_land(dir: &Path, row: &Row, verdict: &str, blocker: &str, clock: &dyn Clock) {
    let path = crate::paths::state_file(dir, "land.json");
    let sequence = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.get("sequence").and_then(Value::as_u64))
        .unwrap_or(0)
        + 1;
    let body = serde_json::json!({
        "schemaVersion": 1,
        "sequence": sequence,
        "observedAt": clock.now().format("%Y-%m-%d %H:%M:%S").to_string(),
        "task": row.slug,
        "sha": row.sha,
        "verdict": verdict,
        "blocker": blocker,
    });
    if let Ok(text) = serde_json::to_string_pretty(&body) {
        let _ = std::fs::create_dir_all(crate::paths::state_dir(dir));
        let _ = crate::atomic::write_atomic(&path, text.as_bytes());
    }
}

/// The checks of a pull request, split into the ones that are red and the ones still running.
pub(super) fn split_checks(view: &Value) -> (Vec<String>, Vec<String>) {
    view.get("statusCheckRollup")
        .and_then(Value::as_array)
        .map(|checks| {
            checks
                .iter()
                .fold((Vec::new(), Vec::new()), |mut acc, check| {
                    let (name, state) = check_state(check);
                    match state {
                        Check::Red => acc.0.push(name),
                        Check::Pending => acc.1.push(name),
                        Check::Green => {}
                    }
                    acc
                })
        })
        .unwrap_or_default()
}

/// The whole id of the judged commit: the receipt holds the short one.
pub(super) fn judged_sha(dir: &Path, row: &Row) -> Result<String, String> {
    git_here(
        dir,
        &[
            "rev-parse",
            "--verify",
            "-q",
            &format!("{}^{{commit}}", row.sha),
        ],
    )
    .map_err(|_| format!("the judged sha {} is not a commit here", row.sha))
}
