//! `medha log event` and `medha log archive`: the append-only monthly log.
//!
//! Both actions validate before taking the
//! lock, so a bad call never touches the vault.
//! The event action and the line it builds live in `event`.

use std::ffi::OsString;
use std::path::Path;

use serde_json::json;

use crate::cli::{Cli, LogAction};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{Document, LogEntry};
use crate::lock::{self, LockOptions};
use crate::secrets;
use crate::verbs::{
    VerbOutput, commit, io_failure, is_kebab_slug, json_pretty, read_snapshot, stamp,
};

mod event;

pub use event::{EVENTS, Prepared, append_event_locked, clean_text, prepare_event};

use event::event_action;

pub(crate) fn month_of(now: &str) -> &str {
    now.get(..7).unwrap_or(now)
}

fn require_dir(dir: &Path) -> Result<(), MedhaError> {
    if dir.is_dir() {
        Ok(())
    } else {
        Err(MedhaError::Usage(format!(
            "not a directory: {}",
            dir.display()
        )))
    }
}

/// # Errors
/// The [`MedhaError`] of whichever contract the call broke.
pub fn run(
    cli: &Cli,
    action: &LogAction,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    match action {
        LogAction::Event {
            project_dir,
            event,
            slug,
            text,
        } => event_action(cli, project_dir, event, slug, text, clock, env),
        LogAction::Archive {
            project_dir,
            project_md,
            slug,
        } => archive_action(cli, project_dir, project_md, slug, clock, env),
    }
}
/// The month log as it is on disk, or a new one; the bytes are `None` for a new one.
pub(crate) fn load_log(
    file: &Path,
    month: &str,
) -> Result<(Option<Vec<u8>>, Document), MedhaError> {
    if file.exists() {
        let bytes = read_snapshot(file)?;
        let doc = Document::from_bytes(&bytes)?;
        Ok((Some(bytes), doc))
    } else {
        Ok((None, Document::parse(format!("# Log {month}\n\n"))?))
    }
}

/// Land the moved blocks: the log first, so a crash in between leaves a task in
/// both files, never in neither.
pub(crate) fn commit_moved(
    log_file: &Path,
    log: (&Document, Option<&[u8]>),
    project_md: &Path,
    project: (&Document, &[u8]),
) -> Result<(), MedhaError> {
    if let Some(logs) = log_file.parent() {
        std::fs::create_dir_all(logs).map_err(|err| io_failure(logs, &err))?;
    }
    commit(log_file, log.0.render_bytes(), log.1)?;
    commit(project_md, project.0.render_bytes(), Some(project.1)).map_err(|err| {
        let message = format!(
            "log written but cannot update {} (task is now in both): {err}",
            project_md.display()
        );
        match err {
            MedhaError::Conflict(_) => MedhaError::Conflict(message),
            _ => MedhaError::Failure(message),
        }
    })
}

pub(crate) fn archived_this_month(log: &Document, slug: &str) -> bool {
    let tail = format!(" · archived · {slug}");
    log.log_entries()
        .iter()
        .any(|entry| matches!(entry, LogEntry::Archived(section) if section.slug == slug))
        || log
            .render()
            .lines()
            .any(|line| line.starts_with("## ") && line.ends_with(&tail))
}

fn archive_action(
    cli: &Cli,
    dir: &Path,
    project_md: &Path,
    slug: &str,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    require_dir(dir)?;
    if !project_md.is_file() {
        return Err(MedhaError::Usage(format!(
            "cannot read {}",
            project_md.display()
        )));
    }
    if slug == "-" || !is_kebab_slug(slug) {
        return Err(MedhaError::Usage(format!("invalid slug \"{slug}\"")));
    }
    let now = stamp(clock);
    let month = month_of(&now);

    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(dir, &options, env)?;

    let log_file = dir.join("logs").join(format!("{month}.md"));
    let (log_before, mut log_doc) = load_log(&log_file, month)?;
    if archived_this_month(&log_doc, slug) {
        return Err(MedhaError::Contract(format!(
            "already archived in {month}: {slug}"
        )));
    }

    let proj_before = read_snapshot(project_md)?;
    let mut proj_doc = Document::from_bytes(&proj_before)?;
    let Some(task) = proj_doc.find_task(slug)? else {
        return Err(MedhaError::Conflict(format!("task not found: {slug}")));
    };
    if !(task.checkbox.is_checked() && task.status() == Some("done")) {
        return Err(MedhaError::Conflict(format!("task is not done: {slug}")));
    }

    let raw_block = proj_doc.remove_task(slug)?;
    let (block, redacted) = secrets::redact_block(&raw_block);
    let mut stderr = String::new();
    if redacted && !cli.json {
        stderr.push_str(&format!(
            "medha: warning: redacted a secret in the archived block of \"{slug}\"\n"
        ));
    }
    log_doc.append_archived_task(&now, slug, &block)?;

    commit_moved(
        &log_file,
        (&log_doc, log_before.as_deref()),
        project_md,
        (&proj_doc, &proj_before),
    )?;

    let stdout = if cli.json {
        json_pretty(&json!({
            "action": "archive",
            "log_file": log_file.display().to_string(),
            "project_file": project_md.display().to_string(),
            "redacted": redacted,
            "slug": slug,
        }))
    } else {
        String::new()
    };
    Ok(VerbOutput::new(stdout, stderr))
}
