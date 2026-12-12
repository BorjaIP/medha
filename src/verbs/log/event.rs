//! The `medha log event` action: validate the call, build the line, append it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::cli::Cli;
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::lock::{self, LockOptions};
use crate::secrets;
use crate::text_safety::safe_text;
use crate::verbs::{
    VerbOutput, commit, io_failure, is_kebab_slug, json_pretty, read_snapshot, stamp,
};

use super::{month_of, require_dir};

/// The events a log line may carry.
pub const EVENTS: [&str; 11] = [
    "init",
    "created",
    "run-started",
    "run-finished",
    "blocked",
    "review",
    "done",
    "reopened",
    "released",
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
pub(super) fn event_action(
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

    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(dir, &options, env)?;
    append_event_locked(dir, month, &line)?;

    let stdout = if cli.json {
        result(true, redacted, None)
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
