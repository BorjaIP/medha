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
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use crate::budget::budget_of_line;
use crate::cli::{Cli, StartArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions, VaultLockGuard};
use crate::text_safety::safe_text;
use crate::verbs::{
    self, Ran, VerbOutput, acceptance_command, command_trust, commit, frontmatter_value,
    git_output, header_of, json_pretty, next_attempt, one_line, project_name, read_snapshot,
    record_gate_refusal, resolve_target, run_dir, run_with_timeout, shell, stamp, waiting_on,
};

/// `review_wip_cap:` when the project does not set one.
const DEFAULT_REVIEW_CAP: usize = 5;
/// The longest the acceptance command may run.
const MAX_BASELINE_SECS: u64 = 300;
/// Overrides the cap above, to a shorter one (tests).
const ENV_BASELINE_TIMEOUT: &str = "MEDHA_BASELINE_TIMEOUT";

pub(crate) fn required_reason(
    raw: Option<&String>,
    flag: &str,
    tabs_too: bool,
) -> Result<Option<String>, MedhaError> {
    match raw {
        None => Ok(None),
        Some(text) => {
            let reason = one_line(text, tabs_too);
            if reason.is_empty() {
                Err(MedhaError::Usage(format!("{flag} needs a reason")))
            } else {
                Ok(Some(reason))
            }
        }
    }
}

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

pub(crate) fn baseline_timeout(env: &dyn Fn(&str) -> Option<OsString>) -> u64 {
    env(ENV_BASELINE_TIMEOUT)
        .and_then(|value| value.into_string().ok())
        .filter(|text| !text.is_empty() && !text.starts_with('0'))
        .filter(|text| text.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|text| text.parse::<u64>().ok())
        .map_or(MAX_BASELINE_SECS, |secs| secs.min(MAX_BASELINE_SECS))
}

/// Run the acceptance command and say what happened. Whatever goes wrong is a
/// fact to record, never a reason to fail the start.
fn measure_baseline(
    slug: &str,
    project_dir: &Path,
    doc: &Document,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
    stderr: &mut String,
    quiet: bool,
) -> String {
    let verify_md = project_dir.join("verify.md");
    if !verify_md.is_file() {
        return format!("skipped · no verify.md · {now}");
    }
    let text = std::fs::read(&verify_md)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let Some(command_line) = acceptance_command(&text) else {
        return format!("skipped · no command in verify.md · {now}");
    };
    if command_trust(&text).is_err() {
        return format!("skipped · command not written by a person · {now}");
    }
    let dir = run_dir(project_dir, doc);
    if !dir.is_dir() {
        return format!("skipped · repo not found · {now}");
    }
    let cap = baseline_timeout(env);
    let sha = git_output(&dir, &["rev-parse", "--short", "HEAD"])
        .filter(|sha| !sha.is_empty())
        .unwrap_or_else(|| "no-git".to_owned());
    if !quiet {
        stderr.push_str(&format!(
            "medha: running the baseline of {slug} (up to {cap}s): {command_line}\n"
        ));
    }
    let mut command = shell(&command_line);
    command.current_dir(&dir);
    match run_with_timeout(command, Duration::from_secs(cap), false) {
        Ran::TimedOut => format!("skipped · command exceeded {cap}s · {now}"),
        Ran::SpawnFailed => format!("skipped · cannot start the command · {now}"),
        Ran::Exited { code, .. } => {
            let colour = if code == 0 { "green" } else { "red" };
            let shown = command_line.replace('`', "'");
            format!("{colour} · exit {code} · {sha} · {now} · `{shown}`")
        }
    }
}

/// One `**Baseline:**` line in the task, replacing an older one. The file is
/// read again: it may have changed while the command ran.
fn write_baseline(file: &Path, slug: &str, baseline: &str) -> Result<(), MedhaError> {
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    if doc.upsert_block(slug, BlockKind::Baseline, baseline)? {
        commit(file, doc.render_bytes(), Some(&before))?;
    }
    Ok(())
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

    // The cap. Counted under the lock, so two starts cannot both see the last
    // free slot. Only an agent's task that is not already running is held
    // back; a task in review is leaving the queue, not adding to it.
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

    // Read again under the lock: of two concurrent starts only one sees backlog.
    let from_backlog = status == "backlog";
    let mut changed = doc.set_status(slug, "in-progress")?;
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

    // An override is written down where the month's history is, under the same
    // lock as the start it allowed. A log that cannot be written does not undo the start.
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
            // Only a lock this process took is released here: under
            // `medha lock run` the guard is the caller's and drop leaves it.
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

/// The ` · checkout:` suffix: the tree the runner stood in, when it is the project's
/// `repo:` or a worktree of it. A run started in a tree the project never named carries
/// no token at all, so `medha verify` keeps judging `repo:`: a checkout of some other
/// repository says nothing about this task, and judging it would bless the wrong code.
fn checkout_token(project_dir: &Path, doc: &Document) -> String {
    let declared = frontmatter_value(doc, "repo").is_some_and(|repo| !repo.is_empty());
    let repo = run_dir(project_dir, doc);
    let same = match (common_dir(Path::new(".")), common_dir(&repo)) {
        (Some(here), Some(theirs)) => here == theirs,
        _ => false,
    };
    if !declared || !same {
        return String::new();
    }
    git_output(Path::new("."), &["rev-parse", "--show-toplevel"])
        .map(|top| format!(" · checkout:{top}"))
        .unwrap_or_default()
}

/// The git directory `dir` shares with every worktree of its repository, so a worktree
/// and its main checkout compare equal and two unrelated repositories do not.
fn common_dir(dir: &Path) -> Option<PathBuf> {
    let raw = git_output(dir, &["rev-parse", "--git-common-dir"])?;
    let path = Path::new(&raw);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    };
    std::fs::canonicalize(path).ok()
}

/// # Errors
/// The [`MedhaError`] of whichever contract the call broke.
pub fn run(
    cli: &Cli,
    args: &StartArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let now = stamp(clock);
    let override_reason = required_reason(args.override_wip.as_ref(), "--override-wip", false)?;
    let waiver = required_reason(args.no_baseline.as_ref(), "--no-baseline", true)?;
    let worktree = args.worktree.as_deref().map(str::trim);
    if let Some(path) = worktree
        && (!Path::new(path).is_absolute() || path.contains(['\n', '\r']))
    {
        return Err(MedhaError::Usage(
            "--worktree needs an absolute path on one line".to_owned(),
        ));
    }
    if args.project.is_some() && args.third.is_some() {
        return Err(MedhaError::Usage(
            "with --project, the run body is --run, not a third argument".to_owned(),
        ));
    }
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let guard = lock::acquire_with(project_dir, &options, env)?;
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    if !args.resume && doc.find_task(slug)?.and_then(|task| task.status()) == Some("in-progress") {
        return Err(MedhaError::Conflict(format!(
            "{slug} is already in progress (pass --resume to take it over)"
        )));
    }
    let body = args
        .run
        .as_deref()
        .or(args.third.as_deref())
        .map(|body| safe_text(&one_line(body, false)))
        .filter(|body| !body.is_empty())
        .unwrap_or_default();
    let harness = crate::harness::detect(env);
    let checkout = checkout_token(project_dir, &doc);
    let run_body = if body.starts_with("started ") {
        format!("{body} · harness:{harness}{checkout}")
    } else if body.is_empty() {
        format!("started {now} · harness:{harness}{checkout}")
    } else {
        format!("started {now} · {body} · harness:{harness}{checkout}")
    };
    let began = begin(
        &Begin {
            file,
            project_dir,
            slug,
            before: &before,
            run_body: &run_body,
            worktree,
            override_reason: override_reason.as_deref(),
            waiver: waiver.as_deref(),
            quiet: cli.json,
            now: &now,
            options: &options,
        },
        &mut doc,
        guard,
        env,
    )?;

    let task = doc.require_task(slug)?;
    let rejected: Vec<String> = task
        .blocks_of(&BlockKind::Rejected)
        .map(|block| block.value.clone())
        .collect();
    let run_value = task
        .block(&BlockKind::Run)
        .map(|block| block.value.clone())
        .unwrap_or_default();

    let stdout = if cli.json {
        json_pretty(&json!({
            "baseline": began.baseline,
            "changed": began.changed || began.baseline.is_some(),
            "override_wip_logged": began.override_logged,
            "path": file.display().to_string(),
            "project": project_name(&doc, project_dir),
            "rejected_before": rejected,
            "run": run_value,
            "slug": slug,
            "status": "in-progress",
        }))
    } else {
        let mut out = String::new();
        if let Some(baseline) = &began.baseline {
            out.push_str(&format!("baseline: {baseline}\n"));
        }
        for value in &rejected {
            out.push_str(&format!("rejected before: {value}\n"));
        }
        out.push_str(&format!("started: {slug} ({})\n", file.display()));
        out
    };
    Ok(VerbOutput::new(stdout, began.stderr))
}
