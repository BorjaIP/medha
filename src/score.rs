//! The confidence a receipt carries: a weighted checklist, not a probability.
//!
//! 100 minus penalties, floored at 0. Four hard zeros stop the evaluation: a guardrail
//! verdict, a failed acceptance command, a verdict given on another commit, and a review
//! that names a commit other than the one the receipt judged. Everything else deducts.
//! `medha verify` writes the number; `medha queue --land` recomputes it and decides.

use std::path::Path;

use serde_json::Value;

use crate::ledger::{BlockKind, TaskBlock};
use crate::verbs::done::{hexes_of, sha_of, verdict_is_stale};
use crate::verbs::verify::glob_matches;
use crate::verbs::{git_output, outcome_in};

/// The empty tree of a SHA-1 repository, the last fallback `judged` uses.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbf2158";
/// The size of change a reviewer can still read as one decision.
const MAX_LINES: u64 = 1000;
/// The length of a whole SHA-1 commit id.
const FULL_SHA: usize = 40;

/// What the checklist scored, and the hard zero that stopped it when one fired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Score {
    /// The number the receipt carries, 0 to 100.
    pub value: u8,
    /// The signal that zeroed the score, when one did.
    pub zero: Option<&'static str>,
}

struct Review {
    sha: String,
    verdict: String,
    severities: Vec<String>,
}

/// `.medha/review.json` beside the work, or `None` when it is missing or malformed.
fn review(dir: &Path) -> Option<Review> {
    let text = std::fs::read_to_string(crate::paths::state_file(dir, "review.json")).ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let field = |name: &str| {
        json.get(name)
            .and_then(Value::as_str)
            .map(|value| value.trim().to_ascii_lowercase())
    };
    let sha = field("sha").filter(|sha| !sha.is_empty())?;
    let verdict = field("verdict")?;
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
        sha,
        verdict,
        severities,
    })
}

/// `diff:+A/-D,Nf[+dirty]` read back as the line count and whether the tree was dirty.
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

/// The files the change touched, in the order `judged` sizes it.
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

/// Two records of the same commit: identical, or one whole sha that starts the other.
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

/// The score and, when it fell short, one line per signal that cost the points.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn assess(dir: &Path, run: &str, task: &TaskBlock) -> (Score, Vec<String>) {
    let review = review(dir);
    let trace = task
        .last_block(&BlockKind::Trace)
        .map_or("", |block| block.value.as_str());
    let sha = sha_of(run).unwrap_or("");

    if review
        .as_ref()
        .is_some_and(|review| review.verdict == "block")
    {
        return zeroed("a guardrail blocks");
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

    let value = total.clamp(0, 100) as u8;
    (Score { value, zero: None }, notes)
}

/// The number alone, for `medha verify`.
#[must_use]
pub fn of(dir: &Path, run: &str, task: &TaskBlock) -> Score {
    assess(dir, run, task).0
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::ledger::Document;
    use crate::verbs::verify::{receipt_of, without_receipt};

    const TASK: &str =
        "- [ ] #task owner::agent status::review slug::x\n  **Trace:** commit abc1234\n";

    fn scratch(tag: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let dir =
            std::env::temp_dir().join(format!("medha-score-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(crate::paths::state_dir(&dir))?;
        Ok(dir)
    }

    fn git(dir: &Path, args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()?;
        assert!(out.status.success(), "git {args:?}: {out:?}");
        Ok(())
    }

    fn reviewed(
        dir: &Path,
        sha: &str,
        verdict: &str,
        severities: &[&str],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let findings: Vec<String> = severities
            .iter()
            .map(|severity| {
                format!(
                    "{{\"file\":\"src/x.rs\",\"line\":1,\"severity\":\"{severity}\",\"what\":\"w\",\"fix\":\"f\"}}"
                )
            })
            .collect();
        let body = format!(
            "{{\"sha\":\"{sha}\",\"verdict\":\"{verdict}\",\"solves\":\"s\",\"findings\":[{}],\"risk\":\"none\"}}",
            findings.join(",")
        );
        fs::write(crate::paths::state_file(dir, "review.json"), body)?;
        Ok(())
    }

    fn task_of(text: &str) -> Result<Document, Box<dyn std::error::Error>> {
        Ok(Document::parse(text)?)
    }

    fn scored(dir: &Path, run: &str) -> Result<u8, Box<dyn std::error::Error>> {
        let doc = task_of(TASK)?;
        let task = doc.find_task("x")?.ok_or("no task")?;
        Ok(of(dir, run, task).value)
    }

    #[test]
    fn the_score_is_100_minus_the_penalties() -> Result<(), Box<dyn std::error::Error>> {
        let clean = scratch("clean")?;
        reviewed(&clean, "abc1234", "pass", &[])?;
        assert_eq!(
            scored(&clean, "outcome passed · sha:abc1234 · diff:+240/-0,2f")?,
            100
        );

        let medium = scratch("medium")?;
        reviewed(&medium, "abc1234", "pass", &["medium"])?;
        assert_eq!(
            scored(&medium, "outcome passed · sha:abc1234 · diff:+240/-0,2f")?,
            95
        );

        let heavy = scratch("heavy")?;
        reviewed(&heavy, "abc1234", "pass", &["high", "medium"])?;
        assert_eq!(
            scored(
                &heavy,
                "outcome passed · sha:abc1234 · diff:+1100/-100,4f+dirty"
            )?,
            50
        );

        let lands = scratch("lands")?;
        reviewed(&lands, "abc1234", "pass", &["high", "medium"])?;
        assert_eq!(
            scored(&lands, "outcome passed · sha:abc1234 · diff:+80/-0,2f")?,
            80
        );

        let blocked = scratch("blocked")?;
        reviewed(&blocked, "abc1234", "block", &[])?;
        let doc = task_of(TASK)?;
        let task = doc.find_task("x")?.ok_or("no task")?;
        assert_eq!(
            of(
                &blocked,
                "outcome passed · sha:abc1234 · diff:+1/-0,1f",
                task
            ),
            Score {
                value: 0,
                zero: Some("a guardrail blocks")
            }
        );

        let failed = scratch("failed")?;
        reviewed(&failed, "abc1234", "pass", &[])?;
        assert_eq!(
            scored(&failed, "outcome failed · sha:abc1234 · diff:+1/-0,1f")?,
            0
        );

        let stale = scratch("stale")?;
        git(&stale, &["init", "-q"])?;
        fs::write(stale.join("a.txt"), "one\n")?;
        git(&stale, &["add", "-A"])?;
        git(&stale, &["commit", "-q", "-m", "one"])?;
        let first = git_output(&stale, &["rev-parse", "--short", "HEAD"]).ok_or("no sha")?;
        fs::write(stale.join("a.txt"), "two\n")?;
        git(&stale, &["add", "-A"])?;
        git(&stale, &["commit", "-q", "-m", "two"])?;
        reviewed(&stale, &first, "pass", &[])?;
        let doc = task_of(&TASK.replace("abc1234", &first))?;
        let task = doc.find_task("x")?.ok_or("no task")?;
        assert_eq!(
            of(
                &stale,
                &format!("outcome passed · sha:{first} · diff:+1/-1,1f"),
                task
            )
            .zero,
            Some("the verdict is stale")
        );

        let elsewhere = scratch("elsewhere")?;
        reviewed(&elsewhere, "ffffff0", "pass", &[])?;
        let doc = task_of(TASK)?;
        let task = doc.find_task("x")?.ok_or("no task")?;
        assert_eq!(
            of(
                &elsewhere,
                "outcome passed · sha:abc1234 · diff:+1/-0,1f",
                task
            )
            .zero,
            Some("the review names another commit")
        );

        let floor = scratch("floor")?;
        reviewed(
            &floor,
            "abc1234",
            "pass",
            &["high", "high", "high", "high", "high"],
        )?;
        let doc = task_of("- [ ] #task owner::agent status::review slug::x\n")?;
        let task = doc.find_task("x")?.ok_or("no task")?;
        assert_eq!(
            of(
                &floor,
                "outcome passed · sha:abc1234 · diff:+1200/-0,1f+dirty",
                task
            )
            .value,
            0
        );

        for dir in [
            clean, medium, heavy, lands, blocked, failed, stale, elsewhere, floor,
        ] {
            let _ = fs::remove_dir_all(dir);
        }
        Ok(())
    }

    #[test]
    fn a_seven_character_prefix_is_not_the_same_commit() {
        let one = format!("abc1234{}", "0".repeat(33));
        let other = format!("abc1234{}", "1".repeat(33));
        assert!(!same_commit(&one, &other));
        assert!(!same_commit(&one[..7], &one));
        assert!(!same_commit(&one, ""));
        assert!(same_commit(&one, &one));
        assert!(same_commit(&one[..7], &one[..7]));
        assert!(same_commit(&one, &format!("{one}{}", "2".repeat(24))));
    }

    #[test]
    fn a_second_verify_replaces_the_confidence() {
        let first = "verified 2026-12-10 09:12 · outcome passed · sha:31167ee · diff:+61/-12,4f · confidence 40 · boundary: tests/run.sh";
        assert_eq!(without_receipt(first), "verified 2026-12-10 09:12");

        let rebuilt = format!(
            "verified 2026-12-10 09:12 · outcome passed{}",
            receipt_of(
                "sha:31167ee",
                Some("diff:+61/-12,4f"),
                95,
                &["tests/run.sh".to_owned()]
            )
        );
        assert_eq!(rebuilt.matches("confidence ").count(), 1, "{rebuilt}");
        assert!(
            rebuilt.ends_with(" · confidence 95 · boundary: tests/run.sh"),
            "{rebuilt}"
        );
        assert!(
            rebuilt
                .find("diff:")
                .is_some_and(|diff| { rebuilt.find("confidence 95").is_some_and(|at| diff < at) }),
            "the number must follow the diff: {rebuilt}"
        );
    }
}
