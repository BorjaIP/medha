//! `medha log event` and `medha log archive`: the append-only monthly log.
//!
//! Replaces `scripts/medha-log.sh`. Both actions validate before taking the
//! lock, so a bad call never touches the vault.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::cli::{Cli, LogAction};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{Document, LogEntry};
use crate::lock::{self, LockOptions};
use crate::secrets;
use crate::text_safety::safe_text;
use crate::verbs::{
    VerbOutput, commit, io_failure, is_kebab_slug, json_pretty, read_snapshot, stamp,
};

/// The events a log line may carry.
pub const EVENTS: [&str; 10] = [
    "init",
    "created",
    "run-started",
    "run-finished",
    "blocked",
    "review",
    "done",
    "reopened",
    "archived",
    "migrated",
];

/// What became of the text of an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prepared {
    /// The text names a credential: nothing is logged.
    Refused { offending: String },
    /// The line to append, and whether a secret was redacted from it.
    Line { line: String, redacted: bool },
}

/// One event is one line: control characters go, newlines become spaces.
/// A forged `- <date> · done · <slug>` cannot ride in on a newline.
#[must_use]
pub fn clean_text(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(*c as u32, 0..=8 | 0x0B | 0x0C | 0x0E..=0x1F))
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect()
}

/// Build the line of an event: refuse credentials, redact secrets, wrap tags.
#[must_use]
pub fn prepare_event(now: &str, event: &str, slug: &str, text: Option<&str>) -> Prepared {
    let base = format!("- {now} · {event} · {slug}");
    let Some(raw) = text else {
        return Prepared::Line {
            line: base,
            redacted: false,
        };
    };
    let cleaned = clean_text(raw);
    if cleaned.trim().is_empty() {
        return Prepared::Line {
            line: base,
            redacted: false,
        };
    }
    if let Some(offending) = secrets::check_refusal(&cleaned) {
        return Prepared::Refused { offending };
    }
    let (redacted_text, redacted) = secrets::redact_line(&cleaned);
    Prepared::Line {
        line: format!("{base} · {}", safe_text(&redacted_text)),
        redacted,
    }
}

/// Append `line` to `<dir>/logs/<month>.md`, creating both when missing.
///
/// The caller holds the vault lock. Returns the path of the log file.
///
/// # Errors
/// A [`MedhaError`] when the directory or the file cannot be written, or the
/// file changed underneath.
pub fn append_event_locked(dir: &Path, month: &str, line: &str) -> Result<PathBuf, MedhaError> {
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).map_err(|err| io_failure(&logs, &err))?;
    let file = logs.join(format!("{month}.md"));
    if file.exists() {
        let before = read_snapshot(&file)?;
        let mut doc = Document::from_bytes(&before)?;
        doc.append_log_event(line)?;
        commit(&file, doc.render_bytes(), Some(&before))?;
    } else {
        let mut doc = Document::parse(format!("# Log {month}\n\n"))?;
        doc.append_log_event(line)?;
        commit(&file, doc.render_bytes(), None)?;
    }
    Ok(file)
}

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

fn event_action(
    cli: &Cli,
    dir: &Path,
    event: &str,
    slug: &str,
    text: &[String],
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    require_dir(dir)?;
    if !EVENTS.contains(&event) {
        return Err(MedhaError::Usage(format!("invalid event \"{event}\"")));
    }
    if slug != "-" && !is_kebab_slug(slug) {
        return Err(MedhaError::Usage(format!("invalid slug \"{slug}\"")));
    }
    let now = stamp(clock);
    let month = month_of(&now);
    let log_file = dir.join("logs").join(format!("{month}.md"));
    let joined = (!text.is_empty()).then(|| text.join(" "));

    let mut stderr = String::new();
    let result = |logged: bool, redacted: bool, refused: Option<&str>| {
        json_pretty(&json!({
            "action": "event",
            "event": event,
            "log_file": log_file.display().to_string(),
            "logged": logged,
            "redacted": redacted,
            "refused_reason": refused,
            "slug": slug,
        }))
    };

    let (line, redacted) = match prepare_event(&now, event, slug, joined.as_deref()) {
        Prepared::Refused { offending } => {
            // Before the lock and before anything is written: logging never
            // blocks the caller, and a refusal leaves no trace.
            if cli.json {
                return Ok(VerbOutput::new(
                    result(false, false, Some(&offending)),
                    stderr,
                ));
            }
            stderr.push_str(&format!(
                "medha: warning: not logged: text names a credential ({offending}); \
                 refusing to record \"{event} · {slug}\", nothing appended\n"
            ));
            return Ok(VerbOutput::new(String::new(), stderr));
        }
        Prepared::Line { line, redacted } => (line, redacted),
    };
    if redacted && !cli.json {
        stderr.push_str(&format!(
            "medha: warning: redacted a secret in the text of \"{event} · {slug}\"\n"
        ));
    }

    let options = LockOptions::from_env(env, cli.wait.as_deref(), "medha log event")?;
    let _guard = lock::acquire_with(dir, &options, clock, env)?;
    append_event_locked(dir, month, &line)?;

    let stdout = if cli.json {
        result(true, redacted, None)
    } else {
        String::new()
    };
    Ok(VerbOutput::new(stdout, stderr))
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

    let options = LockOptions::from_env(env, cli.wait.as_deref(), "medha log archive")?;
    let _guard = lock::acquire_with(dir, &options, clock, env)?;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_are_dropped_and_newlines_flattened() {
        assert_eq!(clean_text("a\nb\r\nc\td\u{1}e\u{7f}"), "a b  c\tde\u{7f}");
    }

    #[test]
    fn prepare_wraps_redacts_and_refuses() {
        let now = "2026-10-13 10:00";
        assert_eq!(
            prepare_event(now, "created", "x", Some("worktree at <branch-name> ready")),
            Prepared::Line {
                line: "- 2026-10-13 10:00 · created · x · worktree at `<branch-name>` ready"
                    .to_owned(),
                redacted: false
            }
        );
        assert!(matches!(
            prepare_event(now, "done", "x", Some("see .env")),
            Prepared::Refused { .. }
        ));
        assert_eq!(
            prepare_event(now, "done", "-", None),
            Prepared::Line {
                line: "- 2026-10-13 10:00 · done · -".to_owned(),
                redacted: false
            }
        );
    }
}
