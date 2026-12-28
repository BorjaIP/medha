use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::verbs::one_line;

pub(crate) fn prs_of(text: &str) -> Vec<u64> {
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
    let mut at = 0;
    while let Some(found) = text[at..].find("/pull/") {
        let start = at + found + "/pull/".len();
        let digits = &text[start..];
        let end = digits
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digits.len());
        let closed = digits[end..]
            .chars()
            .next()
            .is_none_or(|next| !next.is_alphanumeric() && next != '.' && next != '_');
        if closed && let Ok(number) = digits[..end].parse::<u64>() {
            push_pr(&mut prs, number);
        }
        at = start + end;
    }
    prs
}

pub(super) fn push_pr(prs: &mut Vec<u64>, number: u64) {
    if !prs.contains(&number) {
        prs.push(number);
    }
}

#[derive(Clone)]
pub(crate) enum PrState {
    Merged {
        commit: Option<String>,
        head: Option<String>,
    },
    Open {
        state: String,
        head: Option<String>,
    },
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

pub(super) fn view_pr(repo: &Path, number: u64, fields: &str) -> Result<Value, String> {
    let out = Command::new("gh")
        .args(["pr", "view", &number.to_string(), "--json", fields])
        .current_dir(repo)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output();
    let out = match out {
        Ok(out) => out,
        Err(err) => return Err(format!("cannot run gh: {err}")),
    };
    if !out.status.success() {
        let why = one_line(&String::from_utf8_lossy(&out.stderr), true);
        return Err(if why.is_empty() {
            format!("gh pr view {number} failed")
        } else {
            why
        });
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|_| format!("gh pr view {number} answered nothing usable"))
}

pub(crate) fn gh_pr(repo: &Path, number: u64) -> PrState {
    let view = match view_pr(repo, number, "state,mergeCommit,headRefOid") {
        Ok(view) => view,
        Err(why) => return PrState::Unasked(why),
    };
    let state = view.get("state").and_then(Value::as_str).unwrap_or("");
    let head = view
        .get("headRefOid")
        .and_then(Value::as_str)
        .filter(|oid| !oid.is_empty())
        .map(str::to_owned);
    if state != "MERGED" {
        return PrState::Open {
            state: if state.is_empty() {
                "no state".to_owned()
            } else {
                state.to_owned()
            },
            head,
        };
    }
    let commit = view
        .get("mergeCommit")
        .and_then(|commit| commit.get("oid"))
        .and_then(Value::as_str)
        .filter(|oid| !oid.is_empty())
        .map(str::to_owned);
    PrState::Merged { commit, head }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trace_names_a_pr_as_a_number_a_link_or_a_url() {
        assert_eq!(prs_of("commits a1b2c3d · PR #12"), vec![12]);
        assert_eq!(
            prs_of("PR [#77](https://github.com/o/r/pull/77) · closed"),
            vec![77]
        );
        assert_eq!(prs_of("https://github.com/o/r/pull/9 · merged"), vec![9]);
        assert!(prs_of("docs/pull/request.md explains it").is_empty());
        assert!(prs_of("consulted docs/pull/3.md for the shape").is_empty());
        assert!(prs_of("https://github.com/o/r/pull/ · nothing").is_empty());
        assert!(prs_of("https://github.com/o/r/pull/").is_empty());
        assert!(prs_of("PR [#22](https://github.com/o/r/pull/").is_empty());
    }
}
