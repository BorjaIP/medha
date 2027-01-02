use std::ffi::OsString;
use std::path::Path;

use crate::budget::budget_of_line;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, checks};
use crate::lock::{self, LockOptions, VaultLockGuard};
use crate::text_safety::safe_text;
use crate::verbs::{
    self, commit, frontmatter_value, header_of, next_attempt, record_gate_refusal, run_dir,
    verify::run_is_open, waiting_on,
};

mod baseline;
mod checkout;
pub(crate) mod questions;
mod run;
mod tier;

pub(crate) use baseline::baseline_timeout;
use baseline::{measure_baseline, write_baseline};
pub(crate) use run::required_reason;
pub use run::run;

const DEFAULT_REVIEW_CAP: usize = 5;

pub(crate) fn review_cap(doc: &Document) -> (usize, Option<String>) {
    match frontmatter_value(doc, "review_wip_cap") {
        None | Some("") => (DEFAULT_REVIEW_CAP, None),
        Some(value) if value.bytes().all(|b| b.is_ascii_digit()) => {
            (value.parse().unwrap_or(DEFAULT_REVIEW_CAP), None)
        }
        Some(value) => (
            DEFAULT_REVIEW_CAP,
            Some(format!(
                "medha: review_wip_cap: {value} is not a number, using {DEFAULT_REVIEW_CAP}\n"
            )),
        ),
    }
}

pub(crate) struct Begin<'a> {
    pub file: &'a Path,
    pub project_dir: &'a Path,
    pub slug: &'a str,
    pub before: &'a [u8],
    pub run_body: &'a str,
    pub worktree: Option<&'a str>,
    pub override_reason: Option<&'a str>,
    pub waiver: Option<&'a str>,
    pub quiet: bool,
    pub now: &'a str,
    pub options: &'a LockOptions,
}

pub(crate) struct Began {
    pub changed: bool,
    pub baseline: Option<String>,
    pub override_logged: bool,
    pub stderr: String,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn begin(
    req: &Begin,
    doc: &mut Document,
    guard: VaultLockGuard,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Began, MedhaError> {
    let Begin {
        file,
        project_dir,
        slug,
        before,
        run_body,
        worktree,
        override_reason,
        waiver,
        quiet,
        now,
        options,
    } = *req;
    let mut stderr = String::new();
    let (status, owner) = {
        let task = doc.find_task(slug)?.ok_or_else(|| {
            MedhaError::Failure(format!("task {slug} not found in {}", file.display()))
        })?;
        let status = task
            .status()
            .ok_or_else(|| MedhaError::Contract(format!("{slug} has no status:: field")))?
            .to_owned();
        let owner = task.field("owner").map(|f| f.value.clone());
        (status, owner)
    };
    if status == "done" {
        return Err(MedhaError::Conflict(format!("{slug} is already done")));
    }

    let task = doc.require_task(slug)?;
    let freeze = checks::segment(project_dir, task);
    let caps = budget_of_line(header_of(doc, task))
        .map_err(|err| MedhaError::Contract(format!("task '{slug}': {err}")))?
        .unwrap_or_default();
    let attempt = next_attempt(doc, task);
    if let Some(cap) = caps.attempts
        && attempt > cap
    {
        return Err(MedhaError::Budget(format!(
            "refused: attempt {attempt} of {cap}"
        )));
    }
    let waiting = waiting_on(doc, task);
    if !waiting.is_empty() {
        return Err(MedhaError::Conflict(format!(
            "task '{slug}' is waiting on: {} (blocked_by). Start or close them first, \
             or remove them from blocked_by if the dependency is gone.",
            waiting.join(", ")
        )));
    }
    questions::gate(file, before, doc, slug)?;

    let mut overridden = false;
    if owner.as_deref() == Some("agent") && status != "in-progress" && status != "review" {
        let (cap, warning) = review_cap(doc);
        if let Some(warning) = warning
            && !quiet
        {
            stderr.push_str(&warning);
        }
        let in_review: Vec<String> = doc
            .tasks()
            .iter()
            .filter(|t| t.status() == Some("review"))
            .filter_map(|t| t.slug().map(str::to_owned))
            .collect();
        if in_review.len() >= cap {
            if override_reason.is_none() {
                let project = verbs::folder_name(project_dir);
                if let Some(warning) = record_gate_refusal(project_dir, 7, slug, now)
                    && !quiet
                {
                    stderr.push_str(&warning);
                }
                if !stderr.is_empty() {
                    eprint!("{stderr}");
                }
                return Err(MedhaError::ReviewCap(format!(
                    "refusing to start {slug}: {} task(s) of {project} are in review (review_wip_cap {cap})\n  \
                     in review: {}\n  review them first: medha queue {project}\n  \
                     or start anyway and say why: --override-wip \"<reason>\"",
                    in_review.len(),
                    in_review.join(", ")
                )));
            }
            overridden = true;
        }
    }

    let from_backlog = status == "backlog";
    let mut changed = doc.set_status(slug, "in-progress")? || doc.render_bytes() != before;
    let reclaim = doc
        .require_task(slug)?
        .last_block(&BlockKind::Run)
        .is_none_or(|run| status == "blocked" || !run_is_open(&run.value));
    if reclaim {
        doc.append_block(slug, BlockKind::Run, run_body)?;
        changed = true;
    }
    if let Some(path) = worktree {
        changed |= doc.upsert_block(slug, BlockKind::Worktree, path)?;
    }
    if changed {
        commit(file, doc.render_bytes(), Some(before))?;
    }

    let mut override_logged = false;
    if let (true, Some(reason)) = (overridden, override_reason) {
        let month = now.get(..7).unwrap_or(now);
        let day = now.get(..10).unwrap_or(now);
        let line = format!("- override-wip: {slug} · {} · {day}", safe_text(reason));
        match super::log::append_event_locked(project_dir, month, &line) {
            Ok(_) => {
                override_logged = true;
                if !quiet {
                    stderr.push_str(&format!(
                        "override-wip: {slug} · {reason} (logged in logs/{month}.md)\n"
                    ));
                }
            }
            Err(_) if !quiet => stderr.push_str(&format!(
                "medha: warning: the override of {slug} could not be logged in {}\n",
                project_dir
                    .join("logs")
                    .join(format!("{month}.md"))
                    .display()
            )),
            Err(_) => {}
        }
    }

    let mut baseline_written: Option<String> = None;
    if waiver.is_some() || from_backlog {
        let baseline = if let Some(reason) = &waiver {
            format!("waived · {} · {now}", safe_text(reason))
        } else {
            drop(guard);
            let dir = worktree
                .map(Path::new)
                .filter(|path| path.is_dir())
                .map_or_else(|| run_dir(project_dir, doc), Path::to_path_buf);
            measure_baseline(slug, project_dir, &dir, now, env, &mut stderr, quiet)
        };
        let baseline = format!("{baseline}{freeze}");
        let written = if waiver.is_some() {
            write_baseline(file, slug, &baseline)
        } else {
            lock::acquire_with(project_dir, options, env)
                .map_err(MedhaError::from)
                .and_then(|_again| write_baseline(file, slug, &baseline))
        };
        match written {
            Ok(()) => baseline_written = Some(baseline),
            Err(_) if !quiet => stderr.push_str(&format!(
                "medha: warning: {slug} started but its baseline was not written: {baseline}\n"
            )),
            Err(_) => {}
        }
    }

    Ok(Began {
        changed,
        baseline: baseline_written,
        override_logged,
        stderr,
    })
}
