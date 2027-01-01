use std::path::Path;

use serde_json::Value;

use crate::ledger::{BlockKind, TaskBlock};
use crate::verbs::done::{hexes_of, sha_of, verdict_is_stale};
use crate::verbs::verify::glob_matches;
use crate::verbs::{EMPTY_TREE, git_output, outcome_in};

const MAX_LINES: u64 = 1000;
const FULL_SHA: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Score {
    pub value: u8,
    pub zero: Option<&'static str>,
}

struct Review {
    sha: String,
    verdict: String,
    severities: Vec<String>,
}

fn review(dir: &Path) -> Option<Review> {
    let text = std::fs::read_to_string(crate::paths::state_file(dir, "review.json")).ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let field = |name: &str| {
        json.get(name)
            .and_then(Value::as_str)
            .map(|value| value.trim().to_ascii_lowercase())
    };
    let sha = field("sha").filter(|sha| !sha.is_empty());
    let verdict = field("verdict")?;
    if sha.is_none() && verdict != "block" {
        return None;
    }
    let severities = json
        .get("findings")
        .and_then(Value::as_array)
        .map(|findings| {
            findings
                .iter()
                .filter_map(|finding| finding.get("severity").and_then(Value::as_str))
                .map(|severity| severity.trim().to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default();
    Some(Review {
        sha: sha.unwrap_or_default(),
        verdict,
        severities,
    })
}

fn diff_parts(run: &str) -> Option<(u64, u64, bool)> {
    let token = run
        .split([' ', '\t'])
        .find_map(|token| token.strip_prefix("diff:"))?;
    let dirty = token.ends_with("+dirty");
    let body = token.strip_suffix("+dirty").unwrap_or(token);
    let (added, rest) = body.strip_prefix('+')?.split_once('/')?;
    let removed = rest.strip_prefix('-')?.split(',').next()?;
    Some((added.parse().ok()?, removed.parse().ok()?, dirty))
}

fn changed_paths(dir: &Path) -> Option<Vec<String>> {
    let text = git_output(
        dir,
        &[
            "-c",
            "core.quotepath=off",
            "diff",
            "--name-only",
            "origin/main...HEAD",
        ],
    )
    .or_else(|| {
        git_output(
            dir,
            &[
                "-c",
                "core.quotepath=off",
                "diff",
                "--name-only",
                "HEAD~1..HEAD",
            ],
        )
    })
    .or_else(|| {
        git_output(
            dir,
            &[
                "-c",
                "core.quotepath=off",
                "diff",
                "--name-only",
                EMPTY_TREE,
                "HEAD",
            ],
        )
    })?;
    Some(
        text.lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect(),
    )
}

fn same_commit(left: &str, right: &str) -> bool {
    left == right
        || (left.len().min(right.len()) >= FULL_SHA
            && (left.starts_with(right) || right.starts_with(left)))
}

fn zeroed(reason: &'static str) -> (Score, Vec<String>) {
    (
        Score {
            value: 0,
            zero: Some(reason),
        },
        vec![format!("{reason} (0)")],
    )
}

#[must_use]
#[allow(clippy::too_many_lines)]
pub fn assess(dir: &Path, run: &str, task: &TaskBlock) -> (Score, Vec<String>) {
    let review = review(dir);
    let trace = task
        .last_block(&BlockKind::Trace)
        .map_or("", |block| block.value.as_str());
    let sha = sha_of(run).unwrap_or("");

    if let Some(review) = &review
        && review.verdict == "block"
    {
        return zeroed(if review.sha.is_empty() {
            "a guardrail blocks and names no commit"
        } else {
            "a guardrail blocks"
        });
    }
    if outcome_in(run) == Some("failed") {
        return zeroed("the acceptance command failed");
    }
    if verdict_is_stale(dir, sha, trace) {
        return zeroed("the verdict is stale");
    }
    if let Some(review) = &review
        && !same_commit(&review.sha, sha)
    {
        return zeroed("the review names another commit");
    }

    let mut total: i32 = 100;
    let mut notes: Vec<String> = Vec::new();
    match &review {
        Some(review) if review.verdict == "pass" => {}
        Some(_) => {
            total -= 25;
            notes.push("the verdict is not pass -25".to_owned());
        }
        None => {
            total -= 25;
            notes.push("no .medha/review.json -25".to_owned());
        }
    }
    if let Some(review) = &review {
        let count = |severity: &str| review.severities.iter().filter(|s| *s == severity).count();
        let (high, medium) = (count("high"), count("medium"));
        if high > 0 {
            total -= 15 * high as i32;
            notes.push(format!("{high} high finding -{}", 15 * high));
        }
        if medium > 0 {
            total -= 5 * medium as i32;
            notes.push(format!("{medium} medium finding -{}", 5 * medium));
        }
    }

    let mut outside: Vec<String> = Vec::new();
    let scope = task
        .block(&BlockKind::Scope)
        .map_or("", |block| block.value.as_str());
    if !scope.is_empty() {
        let globs: Vec<&str> = scope
            .split(',')
            .map(str::trim)
            .filter(|glob| !glob.is_empty())
            .collect();
        if !globs.is_empty() {
            outside = changed_paths(dir)
                .unwrap_or_default()
                .into_iter()
                .filter(|path| {
                    !globs
                        .iter()
                        .any(|glob| glob_matches(glob.as_bytes(), path.as_bytes()))
                })
                .collect();
        }
    }
    let (lines, dirty) = diff_parts(run).map_or((0, false), |(added, removed, dirty)| {
        (added + removed, dirty)
    });
    let mut wide: Vec<String> = Vec::new();
    if !outside.is_empty() {
        wide.push(format!("outside **Scope:** ({})", outside.join(" ")));
    }
    if lines > MAX_LINES {
        wide.push(format!("{lines} lines changed, over {MAX_LINES}"));
    }
    if !wide.is_empty() {
        total -= 20;
        notes.push(format!("diff {} -20", wide.join(" and ")));
    }

    if hexes_of(trace).is_empty() && !trace.contains("PR ") {
        total -= 10;
        notes.push("**Trace:** names no commit -10".to_owned());
    }
    if dirty {
        total -= 10;
        notes.push("working tree dirty -10".to_owned());
    }
    // green, waived, skipped or missing: no baseline means the pass proves nothing
    let baseline = task
        .block(&BlockKind::Baseline)
        .map_or("", |block| block.value.as_str());
    if !baseline.starts_with("red · ") {
        total -= 50;
        let said = baseline.split(" · ").next().unwrap_or_default();
        let said = if said.is_empty() { "missing" } else { said };
        notes.push(format!("**Baseline:** {said} proves nothing -50"));
    }

    let value = total.clamp(0, 100) as u8;
    (Score { value, zero: None }, notes)
}

#[must_use]
pub fn of(dir: &Path, run: &str, task: &TaskBlock) -> Score {
    assess(dir, run, task).0
}

#[cfg(test)]
mod tests;
