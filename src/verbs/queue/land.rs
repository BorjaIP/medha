use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::clock::Clock;
use crate::config::{self, Transport};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, TaskBlock};
use crate::score;
use crate::verbs::done::landing_refusals;
use crate::verbs::one_line;
use crate::verbs::verify::checkout::checkout_of;
use crate::verbs::{VerbOutput, dir_of, find_project_in_vault, read_snapshot, run_dir};

use super::accept::accept;
use super::behind::refuse_behind;
use super::checks::{gh_view, git_here, judged_sha, record_land, split_checks};
use super::evidence::classify;
use super::loading::{repo_of, review_rows, row_of};
use super::model::{Ctx, Row, Say};
use super::prs::Prs;

pub(super) fn merge_pr(
    dir: &Path,
    row: &Row,
    wait: u64,
    clock: &dyn Clock,
    state: &Path,
) -> Result<(), (u8, String)> {
    let judged = judged_sha(dir, row).map_err(|err| (6, err))?;
    let started = std::time::Instant::now();
    let mut pause = 5u64;
    let number = loop {
        let view = gh_view(dir)?;
        let head = view
            .get("headRefOid")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if head != judged {
            record_land(state, row, "stale", "the head is not the judged sha", clock);
            return Err((
                6,
                format!(
                    "the pull request head is not the judged sha ({} vs {})",
                    head.get(..7).unwrap_or(&head),
                    row.sha
                ),
            ));
        }
        let base = view
            .get("baseRefName")
            .and_then(Value::as_str)
            .unwrap_or("");
        if base != "main" {
            let why = format!("the pull request targets '{base}', not main");
            record_land(state, row, "failed", &why, clock);
            return Err((6, why));
        }
        if view.get("mergeable").and_then(Value::as_str) == Some("CONFLICTING") {
            record_land(
                state,
                row,
                "conflict",
                "the pull request conflicts with main",
                clock,
            );
            return Err((6, "the pull request conflicts with main".to_owned()));
        }
        let (red, pending, owner) = split_checks(&view);
        if !red.is_empty() {
            record_land(state, row, "red", &red.join(", "), clock);
            return Err((
                6,
                format!("the pull request checks are red ({})", red.join(", ")),
            ));
        }
        if !owner.is_empty() {
            record_land(state, row, "owner", &owner.join(", "), clock);
            return Err((
                6,
                format!(
                    "the pull request waits for its owner ({}): a person releases or merges it, there is nothing to fix",
                    owner.join(", ")
                ),
            ));
        }
        if pending.is_empty() {
            let number = view
                .get("number")
                .and_then(Value::as_u64)
                .ok_or((6, "gh pr view answered no number".to_owned()))?;
            refuse_behind(&view, number, state, row, clock)?;
            break number;
        }
        record_land(state, row, "waiting", &pending.join(", "), clock);
        let left = wait.saturating_sub(started.elapsed().as_secs());
        if left == 0 {
            return Err((
                6,
                format!(
                    "the pull request checks are still running ({})",
                    pending.join(", ")
                ),
            ));
        }
        std::thread::sleep(std::time::Duration::from_secs(pause.min(left)));
        pause = (pause * 2).min(30);
    };
    let out = Command::new("gh")
        .args(["pr", "merge", &number.to_string()])
        .args(["--squash", "--delete-branch", "--match-head-commit"])
        .arg(&judged)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| (6, format!("cannot run gh: {err}")))?;
    if !out.status.success() {
        let why = one_line(&String::from_utf8_lossy(&out.stderr), true);
        record_land(state, row, "failed", &why, clock);
        return Err((6, why));
    }
    record_land(state, row, "landed", "", clock);
    Ok(())
}

pub(super) fn push_main(dir: &Path, row: &Row) -> Result<(), (u8, String)> {
    let head = git_here(dir, &["rev-parse", "HEAD"]).map_err(|err| (1, err))?;
    let judged = judged_sha(dir, row).map_err(|err| (1, err))?;
    if head != judged {
        return Err((
            1,
            format!(
                "HEAD is not the judged sha {}, so nothing was pushed",
                row.sha
            ),
        ));
    }
    if !git_here(dir, &["status", "--porcelain", "--untracked-files=no"])
        .map_err(|err| (1, err))?
        .is_empty()
    {
        return Err((
            1,
            "the tree has uncommitted changes, so nothing was pushed".to_owned(),
        ));
    }
    git_here(dir, &["push", "origin", "HEAD:main"]).map_err(|err| (1, err))?;
    let _ = git_here(dir, &["fetch", "-q", "origin", "main"]);
    Ok(())
}

pub(super) fn already_on_main(
    doc: &Document,
    repo: Option<&Path>,
    slugs: &[String],
    prs: &mut Prs,
) -> Vec<String> {
    review_rows(doc)
        .into_iter()
        .filter(|row| slugs.is_empty() || slugs.contains(&row.slug))
        .filter(|row| classify(repo, row, prs).name == Some("merged"))
        .map(|row| row.slug)
        .collect()
}

pub(super) fn land(
    ctx: &Ctx,
    project: &str,
    slugs: &[String],
    lesson: &str,
) -> Result<VerbOutput, MedhaError> {
    let policy = config::read_land(ctx.env)?;
    let file = find_project_in_vault(&ctx.vault, project)?;
    let dir = dir_of(&file);
    let doc = Document::from_bytes(&read_snapshot(&file)?)?;
    let work = run_dir(&dir, &doc);
    let repo = repo_of(&file, &doc, ctx.env);
    let mut say = Say::default();

    let mut candidates: Vec<&TaskBlock> = Vec::new();
    for slug in slugs {
        let Some(task) = doc.find_task(slug)? else {
            say.refuse(3, slug, &format!("{slug} not found in {project}"));
            continue;
        };
        match task.status() {
            Some("done") => say.out.push_str(&format!("{slug}: already done\n")),
            Some("review") => candidates.push(task),
            _ => say.refuse(4, slug, &format!("{slug} is not in review")),
        }
    }
    if slugs.is_empty() {
        candidates = doc
            .tasks()
            .iter()
            .filter(|task| task.status() == Some("review"))
            .collect();
    }
    if candidates.is_empty() {
        return Ok(VerbOutput {
            stdout: format!("nothing in review in {project}\n"),
            exit_code: 1,
            ..VerbOutput::default()
        });
    }

    let mut ready: Vec<(&TaskBlock, u8)> = Vec::new();
    for task in candidates {
        let slug = task.slug().unwrap_or_default();
        let run = task
            .last_block(&BlockKind::Run)
            .map_or("", |block| block.value.as_str());
        // verify and review score the run's checkout, not the project's repo
        let judged = checkout_of(task, work.clone(), ctx.env)?;
        let (score, notes) = score::assess(&judged, run, task);
        if score.value < policy.threshold {
            let why = if notes.is_empty() {
                String::new()
            } else {
                format!(" ({})", notes.join(" · "))
            };
            say.refuse(
                6,
                slug,
                &format!(
                    "refusing: {slug} scores {} below land.threshold {}{why}",
                    score.value, policy.threshold
                ),
            );
            continue;
        }
        ready.push((task, score.value));
    }

    if policy.transport != Transport::None {
        let refusals = landing_refusals(lesson, ready.iter().map(|(task, _)| *task));
        if !refusals.is_empty() {
            for (slug, why) in refusals {
                say.refuse(9, slug, &why);
            }
            return Ok(say.finish());
        }
    }

    let mut landed: Vec<String> = Vec::new();
    for (task, value) in ready {
        let slug = task.slug().unwrap_or_default().to_owned();
        let Some(row) = row_of(task) else {
            continue;
        };
        let moved = match policy.transport {
            Transport::None => Ok(false),
            Transport::Pr => merge_pr(&work, &row, ctx.wait, ctx.clock, &dir).map(|()| true),
            Transport::Push => push_main(&work, &row).map(|()| true),
        };
        match moved {
            Ok(true) => {
                say.out.push_str(&format!(
                    "{slug}: landed through {} · confidence {value}\n",
                    policy.transport.as_str()
                ));
                landed.push(slug);
            }
            Ok(false) => say.out.push_str(&format!(
                "{slug}: confidence {value} · transport {} left it in review\n",
                policy.transport.as_str()
            )),
            Err((code, why)) => say.refuse(
                code,
                &slug,
                &format!("refusing: {slug} did not land: {why}"),
            ),
        }
    }

    let (closing, only_merged) = if landed.is_empty() {
        (
            already_on_main(&doc, repo.as_deref(), slugs, &mut Prs::default()),
            true,
        )
    } else {
        (landed, false)
    };
    if closing.is_empty() {
        return Ok(say.finish());
    }
    let closed = accept(ctx, project, false, only_merged, &closing, lesson)?;
    say.out.push_str(&closed.stdout);
    say.err.push_str(&closed.stderr);
    say.worst = say.worst.max(closed.exit_code);
    Ok(say.finish())
}
