use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::ledger::Document;
use crate::verbs::verify::{receipt_of, without_receipt};

const TASK: &str = "- [ ] #task owner::agent status::review slug::x\n  **Trace:** commit abc1234\n  **Baseline:** red · exit 1 · abc9999 · 2026-12-08 11:20 · `bash tests/run.sh`\n";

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
fn a_block_with_no_sha_scores_zero() -> Result<(), Box<dyn std::error::Error>> {
    let run = "outcome passed · sha:abc1234 · diff:+1/-0,1f";
    let doc = task_of(TASK)?;
    let task = doc.find_task("x")?.ok_or("no task")?;
    let mut dirs = Vec::new();
    let mut score = |sha: &str, verdict: &str| -> Result<Score, Box<dyn std::error::Error>> {
        let dir = scratch(verdict)?;
        reviewed(&dir, sha, verdict, &[])?;
        let score = of(&dir, run, task);
        dirs.push(dir);
        Ok(score)
    };
    assert_eq!(
        score("", "block")?,
        Score {
            value: 0,
            zero: Some("a guardrail blocks and names no commit")
        }
    );
    assert_eq!(
        score("abc1234", "block")?,
        Score {
            value: 0,
            zero: Some("a guardrail blocks")
        }
    );
    assert_eq!(score("", "pass")?.value, 75);
    for dir in dirs {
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
            &["tests/run.sh".to_owned()],
            None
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

#[test]
fn a_task_that_proves_nothing_cannot_land() -> Result<(), Box<dyn std::error::Error>> {
    let run = "outcome passed · sha:abc1234 · diff:+240/-0,2f";
    let mut dirs = Vec::new();
    for (baseline, said) in [
        (
            Some("green · exit 0 · abc9999 · 2026-12-08 11:20 · `true`"),
            "green",
        ),
        (Some("waived · docs only · 2026-12-08 11:20"), "waived"),
        (
            Some("skipped · no acceptance command · 2026-12-08 11:20"),
            "skipped",
        ),
        (None, "missing"),
    ] {
        let dir = scratch("proves-nothing")?;
        reviewed(&dir, "abc1234", "pass", &[])?;
        let block = baseline
            .map(|value| format!("  **Baseline:** {value}\n"))
            .unwrap_or_default();
        let doc = task_of(&format!(
            "- [ ] #task owner::agent status::review slug::x\n  **Trace:** commit abc1234\n{block}"
        ))?;
        let task = doc.find_task("x")?.ok_or("no task")?;
        let (score, notes) = assess(&dir, run, task);
        assert_eq!(score.value, 50, "{said}: {notes:?}");
        assert!(
            notes.iter().any(|note| note.contains(said)),
            "{said}: {notes:?}"
        );
        dirs.push(dir);
    }
    for dir in dirs {
        let _ = fs::remove_dir_all(dir);
    }
    Ok(())
}
