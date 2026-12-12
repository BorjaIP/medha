use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::verbs::one_line;

/// The pull requests a Run or a Trace line cites: `PR #12`, `PR#12`, or `(#12)`.
pub(super) fn prs_of(text: &str) -> Vec<u64> {
    let mut prs = Vec::new();
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'#' {
            at += 1;
            continue;
        }
        let mut end = at + 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == at + 1 {
            at += 1;
            continue;
        }
        let before = text[..at].trim_end().to_ascii_lowercase();
        if (before.ends_with("pr") || before.ends_with('('))
            && let Ok(number) = text[at + 1..end].parse::<u64>()
        {
            push_pr(&mut prs, number);
        }
        at = end;
    }
    prs
}

pub(super) fn push_pr(prs: &mut Vec<u64>, number: u64) {
    if !prs.contains(&number) {
        prs.push(number);
    }
}

/// What `gh pr view` answered about a number, once per run.
#[derive(Clone)]
pub(super) enum PrState {
    /// Merged, with the squash commit when the forge reported one.
    Merged(Option<String>),
    /// The forge answered with a state that is not `MERGED`.
    Open(String),
    /// The call itself failed: nothing was learned about the pull request.
    Unasked(String),
}

#[derive(Default)]
pub(super) struct Prs {
    pub(super) seen: HashMap<(PathBuf, u64), PrState>,
}

pub(super) fn pr_state(repo: &Path, number: u64, cache: &mut Prs) -> PrState {
    let key = (repo.to_path_buf(), number);
    if let Some(state) = cache.seen.get(&key) {
        return state.clone();
    }
    let state = gh_pr(repo, number);
    cache.seen.insert(key, state.clone());
    state
}

/// `gh pr view <N> --json state,mergeCommit`, run inside the project's repository.
pub(super) fn gh_pr(repo: &Path, number: u64) -> PrState {
    let out = Command::new("gh")
        .args([
            "pr",
            "view",
            &number.to_string(),
            "--json",
            "state,mergeCommit",
        ])
        .current_dir(repo)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output();
    let out = match out {
        Ok(out) => out,
        Err(err) => return PrState::Unasked(format!("cannot run gh: {err}")),
    };
    if !out.status.success() {
        let why = one_line(&String::from_utf8_lossy(&out.stderr), true);
        return PrState::Unasked(if why.is_empty() {
            format!("gh pr view {number} failed")
        } else {
            why
        });
    }
    let Ok(view) = serde_json::from_slice::<Value>(&out.stdout) else {
        return PrState::Unasked(format!("gh pr view {number} answered nothing usable"));
    };
    let state = view.get("state").and_then(Value::as_str).unwrap_or("");
    if state != "MERGED" {
        return PrState::Open(if state.is_empty() {
            "no state".to_owned()
        } else {
            state.to_owned()
        });
    }
    let commit = view
        .get("mergeCommit")
        .and_then(|commit| commit.get("oid"))
        .and_then(Value::as_str)
        .filter(|oid| !oid.is_empty())
        .map(str::to_owned);
    PrState::Merged(commit)
}
