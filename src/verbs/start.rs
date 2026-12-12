//! `medha start`: a task says in-progress while it is worked on.
//!
//! The
//! task is moved to `status::in-progress`, gets a `**Run:**` line when it has
//! none and, on a `backlog` -> `in-progress` transition, a `**Baseline:**` line
//! recording what the acceptance command of `verify.md` said before the work.
//!
//! The acceptance command runs **outside** the vault lock: a command that
//! writes to the vault would otherwise wait on its own caller.

use std::ffi::OsString;
use std::path::Path;

use crate::budget::budget_of_line;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions, VaultLockGuard};
use crate::text_safety::safe_text;
use crate::verbs::{
    self, commit, frontmatter_value, header_of, next_attempt, record_gate_refusal, waiting_on,
};

mod baseline;
mod checkout;
pub(crate) mod questions;
mod run;

pub(crate) use baseline::baseline_timeout;
use baseline::{measure_baseline, write_baseline};
pub(crate) use run::required_reason;
pub use run::run;

/// `review_wip_cap:` when the project does not set one.
const DEFAULT_REVIEW_CAP: usize = 5;

/// The cap on tasks in review, and a warning when the setting is not a number.
fn review_cap(doc: &Document) -> (usize, Option<String>) {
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

/// What starting a task needs once the vault lock is held and `doc` was read from `before`.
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

/// What `begin` did.
pub(crate) struct Began {
    pub changed: bool,
    pub baseline: Option<String>,
    pub override_logged: bool,
    pub stderr: String,
}

/// Move the task to `in-progress`: the review cap, the **Run:** line, the override log and the
/// baseline. `doc` keeps the edits, so the caller can read the task after. Takes the lock guard
/// because the baseline runs outside the lock.
///
/// # Errors
/// The [`MedhaError`] of whichever contract the call broke.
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
    if doc.require_task(slug)?.block(&BlockKind::Run).is_none() {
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
            measure_baseline(slug, project_dir, doc, now, env, &mut stderr, quiet)
        };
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
