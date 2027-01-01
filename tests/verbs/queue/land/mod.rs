use std::fs;
use std::path::{Path, PathBuf};

use crate::common::{Scratch, TestResult, read};
use crate::queue::{LESSON, board, git, repo_with_remote, review};

mod behind;
mod config;
mod lesson;
mod pr;

fn policy(scratch: &Scratch, lines: &str) -> Result<(), Box<dyn std::error::Error>> {
    let path = scratch.root.join("config").join("medha").join("config.md");
    let mut text = read(&path)?;
    text.push_str(lines);
    fs::write(path, text)?;
    Ok(())
}

fn review_json(
    repo: &Path,
    sha: &str,
    verdict: &str,
    severities: &[&str],
) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(repo.join(".medha"))?;
    let findings: Vec<String> = severities
        .iter()
        .map(|severity| {
            format!(
                "{{\"file\":\"src/x.rs\",\"line\":1,\"severity\":\"{severity}\",\"what\":\"w\",\"fix\":\"f\"}}"
            )
        })
        .collect();
    fs::write(
        repo.join(".medha").join("review.json"),
        format!(
            "{{\"sha\":\"{sha}\",\"verdict\":\"{verdict}\",\"solves\":\"s\",\"findings\":[{}],\"risk\":\"none\"}}",
            findings.join(",")
        ),
    )?;
    Ok(())
}

fn landed_task(head: &str) -> String {
    review(
        "ready",
        &[
            "**Title:** ready",
            &format!(
                "**Run:** verified 2026-12-09 10:00 · outcome passed · sha:{head} · diff:+1/-0,1f · confidence 100"
            ),
            &format!("**Trace:** commit {head}"),
        ],
    )
}

#[cfg(unix)]
fn fake_gh(dir: &Path, view: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(dir)?;
    fs::write(dir.join("view.json"), view)?;
    let script = dir.join("gh");
    fs::write(
        &script,
        "#!/bin/sh\ncase \"$1 $2\" in\n  \"pr view\") cat \"$(dirname \"$0\")/view.json\" ;;\n  \"pr merge\") echo \"$*\" > \"$(dirname \"$0\")/merged\" ;;\n  *) echo \"unexpected: $*\" >&2; exit 1 ;;\nesac\n",
    )?;
    let mut mode = fs::metadata(&script)?.permissions();
    mode.set_mode(0o755);
    fs::set_permissions(&script, mode)?;
    Ok(dir.to_path_buf())
}

#[test]
fn a_task_is_scored_in_the_checkout_its_run_names() -> TestResult {
    let scratch = Scratch::new("queue-land-checkout")?;
    let (repo, base, _head) = repo_with_remote(&scratch)?;
    policy(&scratch, "land.transport: none\n")?;
    git(&repo, &["worktree", "add", "-q", "../wt", &base])?;
    let wt = scratch.root.join("wt");
    board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &review(
            "ready",
            &[
                "**Title:** ready",
                "**Scope:** src/**",
                &format!(
                    "**Run:** verified 2026-12-09 10:00 · outcome passed · sha:{base} · diff:+1/-0,1f · checkout:{}",
                    wt.display()
                ),
                &format!("**Trace:** commit {base}"),
            ],
        ),
    )?;
    // the repo's own tree changed a.txt, which is outside the scope; the worktree did not
    review_json(&wt, &base, "pass", &["medium"])?;

    let out = scratch.run(&["queue", "--land", "atlas", "ready"])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("ready: confidence 95 · transport none left it in review"),
        "{}",
        out.stdout
    );
    Ok(())
}

#[test]
fn a_score_below_the_threshold_is_refused_with_the_signals_that_cost_it() -> TestResult {
    let scratch = Scratch::new("queue-land-low")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    policy(&scratch, "land.transport: push\n")?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &["high", "high"])?;
    let before = read(&file)?;

    let out = scratch.run(&["queue", "--land", "atlas", "--lesson", LESSON])?;
    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("scores 70 below land.threshold 80"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("2 high finding -30"), "{}", out.stderr);
    assert_eq!(read(&file)?, before, "a refusal wrote the ledger");
    assert_eq!(
        git(&repo, &["rev-parse", "origin/main"])?,
        git(&repo, &["rev-parse", &format!("{head}^")])?,
        "a refusal pushed"
    );
    Ok(())
}

#[test]
fn a_score_at_the_threshold_lands_through_push_and_closes_through_accept() -> TestResult {
    let scratch = Scratch::new("queue-land-push")?;
    let (repo, _, head) = repo_with_remote(&scratch)?;
    policy(&scratch, "land.transport: push\nland.threshold: 80\n")?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &landed_task(&head),
    )?;
    review_json(&repo, &head, "pass", &["high", "medium"])?;

    let out = scratch.run(&["queue", "--land", "atlas", "ready", "--lesson", LESSON])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("ready: landed through push · confidence 80"),
        "{}",
        out.stdout
    );
    assert!(out.stdout.contains("ready: done"), "{}", out.stdout);
    assert_eq!(
        git(&repo, &["rev-parse", "origin/main"])?,
        git(&repo, &["rev-parse", "HEAD"])?,
        "main did not move"
    );
    let text = read(&file)?;
    assert!(text.contains("status::done"), "{text}");
    assert!(
        text.contains(&format!("commit {head}")),
        "the trace lost the merge sha: {text}"
    );
    assert!(text.contains("notes/lessons#ready"), "{text}");
    assert!(
        read(&scratch.project_dir("atlas").join("logs").join("2026-12.md"))?
            .contains("· done · ready"),
        "no done event"
    );
    Ok(())
}

#[test]
fn the_none_transport_prints_the_score_and_closes_only_what_main_already_holds() -> TestResult {
    let scratch = Scratch::new("queue-land-none")?;
    let (repo, base, head) = repo_with_remote(&scratch)?;
    policy(&scratch, "land.transport: none\n")?;
    let file = board(
        &scratch,
        &format!("repo: {}\n", repo.display()),
        &[
            landed_task(&head),
            review(
                "merged",
                &[
                    "**Title:** merged",
                    &format!("**Run:** verified 2026-12-09 10:00 · outcome passed · sha:{head} · diff:+1/-0,1f · confidence 90"),
                    &format!("**Trace:** commit {base}"),
                ],
            ),
        ]
        .concat(),
    )?;
    review_json(&repo, &head, "pass", &[])?;

    let out = scratch.run(&["queue", "--land", "atlas", "ready"])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("ready: confidence 100 · transport none left it in review"),
        "{}",
        out.stdout
    );
    assert!(read(&file)?.contains("status::review"), "none closed it");

    let out = scratch.run(&["queue", "--land", "atlas", "merged", "--lesson", LESSON])?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("merged: done"), "{}", out.stdout);
    assert_eq!(read(&file)?.matches("status::review").count(), 1);
    Ok(())
}
