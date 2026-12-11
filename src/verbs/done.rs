//! `medha done`: close a task in review, send it back with `--reopen`, or
//! release its claim with `--release`.
//!
//! It edits the note under the vault lock, with the guardrails of `docs/guardrails.md` (trace, verdict, lesson), and
//! writes `notes/lessons.md` before `project.md` so a task never points at a
//! lesson that failed to land.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::cli::{Cli, DoneArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::text_safety::safe_text;
use crate::verbs::log::{Prepared, append_event_locked, prepare_event};
use crate::verbs::{
    Target, VerbOutput, block_of, commit, frontmatter_value, git_output, io_failure, json_pretty,
    one_line, project_name, read_snapshot, resolve_target, stamp,
};

/// Lower-case words between single spaces, so that case, punctuation and line
/// wrapping never decide whether two sentences are the same one.
#[must_use]
pub fn normalize_words(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_punctuation() || c.is_whitespace() {
                ' '
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The word after `outcome ` in a Run line: `passed`, `failed`, `budget-stop` or `aborted`.
fn outcome_of(run: &str) -> Option<&str> {
    const WORDS: [&str; 4] = ["passed", "failed", "budget-stop", "aborted"];
    run.match_indices("outcome").find_map(|(at, word)| {
        let rest = &run[at + word.len()..];
        let after = rest.trim_start_matches([' ', '\t']);
        if after.len() == rest.len() {
            return None;
        }
        WORDS.into_iter().find(|w| after.starts_with(w))
    })
}

/// `sha:<hex>` token of a Run line.
pub(crate) fn sha_of(run: &str) -> Option<&str> {
    run.split([' ', '\t'])
        .find_map(|token| token.strip_prefix("sha:"))
        .map(|hex| {
            let end = hex
                .bytes()
                .position(|b| !matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                .unwrap_or(hex.len());
            &hex[..end]
        })
        .filter(|hex| !hex.is_empty())
}

/// Commit-looking tokens (7 to 40 lower-case hex digits) of a Trace value.
pub(crate) fn hexes_of(trace: &str) -> Vec<&str> {
    trace
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| {
            (7..=40).contains(&token.len())
                && token
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
        .collect()
}

/// The git repository the project's `repo:` names, if it is one on this machine.
fn note_repo(
    project_dir: &Path,
    doc: &Document,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    let raw = frontmatter_value(doc, "repo").filter(|raw| !raw.is_empty())?;
    let home = env("HOME").map(PathBuf::from);
    let dir = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.clone()?.join(rest)
    } else {
        let beside = project_dir.join(raw);
        if beside.is_dir() {
            beside
        } else {
            let name = raw.trim_end_matches('/');
            let name = name.strip_suffix(".git").unwrap_or(name);
            let name = name.rsplit('/').next().unwrap_or(name);
            let name = name.rsplit(':').next().unwrap_or(name);
            if name.is_empty() {
                return None;
            }
            let base = env("MEDHA_REPOS")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .or_else(|| home.map(|h| h.join("projects")))?;
            base.join(name)
        }
    };
    git_output(&dir, &["rev-parse", "--git-dir"]).map(|_| dir)
}

pub(crate) fn on_main(repo: &Path, commit: &str) -> bool {
    git_output(
        repo,
        &[
            "merge-base",
            "--is-ancestor",
            &format!("{commit}^{{commit}}"),
            "origin/main",
        ],
    )
    .is_some()
}

/// True when `origin/main` resolves in `repo`. `on_main` fails the same way for
/// "not an ancestor" and for "no such ref", so the caller that has to tell
/// `pending` from `unknown` asks this first.
pub(crate) fn has_origin_main(repo: &Path) -> bool {
    git_output(
        repo,
        &["rev-parse", "--verify", "-q", "origin/main^{commit}"],
    )
    .is_some()
}

/// True when a pass was given on a commit that is no longer the head. A commit
/// that already reached `origin/main` is exempt: the head moving on is then
/// main moving on, not work changing under its verdict.
pub(crate) fn verdict_is_stale(repo: &Path, sha: &str, trace: &str) -> bool {
    if sha.is_empty() {
        return false;
    }
    let Some(head) = git_output(repo, &["rev-parse", "HEAD"]) else {
        return false;
    };
    if std::iter::once(sha)
        .chain(hexes_of(trace))
        .any(|commit| on_main(repo, commit))
    {
        return false;
    }
    let full = git_output(
        repo,
        &["rev-parse", "--verify", "-q", &format!("{sha}^{{commit}}")],
    )
    .unwrap_or_default();
    full != head
}

/// What the task looked like when the lock was taken.
struct Snapshot {
    status: String,
    owner: String,
    checked: bool,
    title: String,
    trace: Option<String>,
    run: Option<String>,
}

fn snapshot(doc: &Document, slug: &str) -> Result<Snapshot, MedhaError> {
    let task = doc
        .find_task(slug)?
        .ok_or_else(|| MedhaError::Conflict(format!("task not found: {slug}")))?;
    let status = task
        .status()
        .ok_or_else(|| MedhaError::Contract(format!("{slug} has no status:: field")))?
        .to_owned();
    Ok(Snapshot {
        status,
        owner: task
            .field("owner")
            .map_or("agent", |f| f.value.as_str())
            .to_owned(),
        checked: task.checkbox.is_checked(),
        title: task
            .block(&BlockKind::Title)
            .map(|b| b.value.clone())
            .unwrap_or_default(),
        trace: task.block(&BlockKind::Trace).map(|b| b.value.clone()),
        run: task.last_block(&BlockKind::Run).map(|b| b.value.clone()),
    })
}

struct Report<'a> {
    cli: &'a Cli,
    target: &'a Target,
    project: String,
    status: &'a str,
    human: String,
    changed: bool,
    lesson_recorded: bool,
    log_written: bool,
    stderr: String,
}

impl Report<'_> {
    fn finish(self) -> VerbOutput {
        let stdout = if self.cli.json {
            json_pretty(&json!({
                "changed": self.changed,
                "lesson_recorded": self.lesson_recorded,
                "log_written": self.log_written,
                "path": self.target.file.display().to_string(),
                "project": self.project,
                "slug": self.target.slug,
                "status": self.status,
            }))
        } else {
            format!("{}\n", self.human)
        };
        VerbOutput::new(stdout, self.stderr)
    }
}

/// # Errors
/// The [`MedhaError`] of whichever contract the call broke.
pub fn run(
    cli: &Cli,
    args: &DoneArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let reopen_raw = args.reopen.as_deref();
    let release_raw = args.release.as_deref();
    if reopen_raw.is_some() && release_raw.is_some() {
        return Err(MedhaError::Usage(
            "--reopen cannot be combined with --release".to_owned(),
        ));
    }
    let flag = match (reopen_raw, release_raw) {
        (Some(_), _) => Some("--reopen"),
        (_, Some(_)) => Some("--release"),
        _ => None,
    };
    if let Some(flag) = flag
        && (args.trace.is_some()
            || args.run.is_some()
            || args.note.is_some()
            || args.lesson.is_some()
            || args.force)
    {
        return Err(MedhaError::Usage(format!(
            "{flag} cannot be combined with --trace, --run, --note, --lesson or --force"
        )));
    }
    let reopen = reopen_raw
        .map(|raw| required_reason(raw, "--reopen"))
        .transpose()?;
    let release = release_raw
        .map(|raw| required_reason(raw, "--release"))
        .transpose()?;
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&target.project_dir, &options, env)?;
    match (reopen, release) {
        (Some(reason), _) => reopen_task(cli, &target, &reason, clock),
        (None, Some(reason)) => release_task(cli, &target, &reason, clock),
        (None, None) => close_task(cli, args, &target, clock, env),
    }
}

fn required_reason(raw: &str, flag: &str) -> Result<String, MedhaError> {
    let reason = one_line(raw, true);
    if reason.is_empty() {
        return Err(MedhaError::Usage(format!("{flag} needs a reason")));
    }
    Ok(reason)
}

pub(crate) fn append_lessons(project_dir: &Path, entries: &str) -> Result<(), MedhaError> {
    let notes = project_dir.join("notes");
    std::fs::create_dir_all(&notes).map_err(|err| io_failure(&notes, &err))?;
    let path = notes.join("lessons.md");
    match std::fs::read(&path) {
        Ok(existing) if !existing.is_empty() => {
            let mut after = existing.clone();
            if !after.ends_with(b"\n") {
                after.push(b'\n');
            }
            after.extend_from_slice(entries.as_bytes());
            commit(&path, &after, Some(&existing))
        }
        Ok(existing) => {
            let after = format!("# Lessons\n\n{entries}");
            commit(&path, after.as_bytes(), Some(&existing))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let after = format!("# Lessons\n\n{entries}");
            commit(&path, after.as_bytes(), None)
        }
        Err(err) => Err(io_failure(&path, &err)),
    }
}

fn optional_text(raw: Option<&String>, tabs_too: bool) -> Option<String> {
    raw.map(|text| one_line(text, tabs_too))
        .filter(|text| !text.is_empty())
}

#[allow(clippy::too_many_lines)]
fn close_task(
    cli: &Cli,
    args: &DoneArgs,
    target: &Target,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let trace_arg = optional_text(args.trace.as_ref(), false);
    let run_arg = optional_text(args.run.as_ref(), false);
    let note_arg = optional_text(args.note.as_ref(), false);
    let lesson_arg = args.lesson.as_ref().map(|text| one_line(text, true));
    let now = stamp(clock);

    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let seen = snapshot(&doc, slug)?;
    let project = project_name(&doc, project_dir);

    let report = |human: String, changed, lesson_recorded, log_written, stderr| {
        Report {
            cli,
            target,
            project: project.clone(),
            status: "done",
            human,
            changed,
            lesson_recorded,
            log_written,
            stderr,
        }
        .finish()
    };

    if seen.status == "done" && seen.checked {
        return Ok(report(
            format!("{slug}: already done"),
            false,
            false,
            false,
            String::new(),
        ));
    }

    let agent = seen.owner != "me";
    if agent {
        if seen.status != "review" {
            return Err(MedhaError::Contract(format!(
                "{slug} is not in review (status is {})",
                seen.status
            )));
        }
    } else if !matches!(seen.status.as_str(), "backlog" | "in-progress" | "review") {
        return Err(MedhaError::Contract(format!(
            "{slug} cannot be closed from status {}",
            seen.status
        )));
    }

    let has_trace = trace_arg.is_some() || seen.trace.as_deref().is_some_and(|t| !t.is_empty());
    if agent && !has_trace {
        return Err(MedhaError::Verification(format!(
            "{slug} has no **Trace:**, so there is nothing to close on"
        )));
    }

    if agent
        && !args.force
        && let Some(run) = seen.run.as_deref()
    {
        match outcome_of(run) {
            Some(word @ ("failed" | "budget-stop" | "aborted")) => {
                return Err(MedhaError::Refusal(format!(
                    "refusing: the verdict does not match the head ({slug} is [{word}]; --force closes it anyway)"
                )));
            }
            Some("passed") => {
                if let (Some(sha), Some(repo)) = (sha_of(run), note_repo(project_dir, &doc, env))
                    && verdict_is_stale(&repo, sha, seen.trace.as_deref().unwrap_or(""))
                {
                    return Err(MedhaError::Refusal(format!(
                        "refusing: the verdict does not match the head ({slug} is [stale]: verified at {sha}; verify again, or --force)"
                    )));
                }
            }
            _ => {}
        }
    }

    // The lesson is required of an agent's task and optional for a person's,
    // but one that is given has to say something.
    let lesson = match lesson_arg {
        Some(text) if normalize_words(&text).is_empty() => {
            return Err(MedhaError::Lesson(
                "the lesson is blank: say what you would want to know next time".to_owned(),
            ));
        }
        Some(text) => Some(text),
        None if agent => {
            return Err(MedhaError::Lesson(
                "closing a task needs a lesson: --lesson \"<what you would want to know next time>\""
                    .to_owned(),
            ));
        }
        None => None,
    };
    if let Some(text) = &lesson
        && normalize_words(text) == normalize_words(&seen.title)
    {
        return Err(MedhaError::Lesson(format!(
            "the lesson restates the title of {slug}: say what you would want to know next time"
        )));
    }

    // The lesson lands before the note moves: a task must not read as done
    // with a link to a lesson that could not be written.
    if let Some(text) = &lesson {
        let day = clock.now().format("%Y-%m-%d");
        let entry = format!("- {day} · `{slug}` · {}\n", safe_text(text));
        append_lessons(project_dir, &entry)?;
    }

    doc.set_status(slug, "done")?;
    if let Some(run) = &run_arg {
        doc.upsert_block(slug, BlockKind::Run, &safe_text(run))?;
    }
    if let Some(trace) = &trace_arg {
        let trace = safe_text(trace);
        let current = block_of(doc.require_task(slug)?, &BlockKind::Trace).to_owned();
        let new = normalize_words(&trace);
        let value = if current.is_empty() {
            trace
        } else if new.is_empty() || normalize_words(&current).contains(&new) {
            current
        } else {
            format!("{current} · {trace}")
        };
        doc.upsert_block(slug, BlockKind::Trace, &value)?;
    }
    if lesson.is_some() {
        let link = format!("[[notes/lessons#{slug}]]");
        let current = doc
            .require_task(slug)?
            .block(&BlockKind::Trace)
            .map(|block| block.value.clone());
        if let Some(current) = current
            && !current.contains(&link)
        {
            let updated = format!("{current} · lesson: {link}");
            doc.upsert_block(slug, BlockKind::Trace, &updated)?;
        }
    }
    if let Some(note) = &note_arg {
        doc.append_block(slug, BlockKind::Note, &safe_text(note))?;
    }
    commit(file, doc.render_bytes(), Some(&before))?;

    // Logging never fails the close: the task is done whether or not the line landed.
    let mut stderr = String::new();
    let month = now.get(..7).unwrap_or(&now);
    let line = format!("- {now} · done · {slug}");
    let log_written = match append_event_locked(project_dir, month, &line) {
        Ok(_) => true,
        Err(_) => {
            if !cli.json {
                stderr.push_str(&format!(
                    "medha: warning: {slug} is done but was not logged\n"
                ));
            }
            false
        }
    };
    Ok(report(
        format!("{slug}: done"),
        true,
        lesson.is_some(),
        log_written,
        stderr,
    ))
}

fn reopen_task(
    cli: &Cli,
    target: &Target,
    reason: &str,
    clock: &dyn Clock,
) -> Result<VerbOutput, MedhaError> {
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let now = stamp(clock);
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let seen = snapshot(&doc, slug)?;
    let project = project_name(&doc, project_dir);
    let note = format!("Reopened: {}", safe_text(reason));

    let already = seen.status == "in-progress"
        && doc
            .require_task(slug)?
            .blocks_of(&BlockKind::Note)
            .any(|block| block.value == note);
    let report = |human: String, changed, log_written, stderr| {
        Report {
            cli,
            target,
            project: project.clone(),
            status: "in-progress",
            human,
            changed,
            lesson_recorded: false,
            log_written,
            stderr,
        }
        .finish()
    };
    if already {
        return Ok(report(
            format!("{slug}: already reopened"),
            false,
            false,
            String::new(),
        ));
    }
    if seen.owner != "agent" || seen.status != "review" {
        return Err(MedhaError::Contract(format!(
            "{slug} cannot be reopened: it must be an agent task in review (owner {}, status {})",
            seen.owner, seen.status
        )));
    }

    // Run and Trace stay as they are, so a later run resumes with the original start.
    doc.set_status(slug, "in-progress")?;
    doc.append_block(slug, BlockKind::Note, &note)?;
    commit(file, doc.render_bytes(), Some(&before))?;

    let mut stderr = String::new();
    let month = now.get(..7).unwrap_or(&now);
    let log_written = match prepare_event(&now, "reopened", slug, Some(reason)) {
        Prepared::Refused { offending } => {
            if !cli.json {
                stderr.push_str(&format!(
                    "medha: warning: not logged: text names a credential ({offending}); \
                     refusing to record \"reopened · {slug}\", nothing appended\n"
                ));
            }
            false
        }
        Prepared::Line { line, .. } => match append_event_locked(project_dir, month, &line) {
            Ok(_) => true,
            Err(_) => {
                if !cli.json {
                    stderr.push_str(&format!(
                        "medha: warning: {slug} was reopened but not logged\n"
                    ));
                }
                false
            }
        },
    };
    Ok(report(
        format!("{slug}: in-progress (reopened)"),
        true,
        log_written,
        stderr,
    ))
}

fn release_task(
    cli: &Cli,
    target: &Target,
    reason: &str,
    clock: &dyn Clock,
) -> Result<VerbOutput, MedhaError> {
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let now = stamp(clock);
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let seen = snapshot(&doc, slug)?;
    let project = project_name(&doc, project_dir);
    if seen.status != "in-progress" {
        return Err(MedhaError::Contract(format!(
            "{slug} cannot be released: it is {}, not in-progress (a task in review goes back with --reopen)",
            seen.status
        )));
    }

    let note = format!("Released: {}", safe_text(reason));
    doc.set_status(slug, "backlog")?;
    doc.append_block(slug, BlockKind::Note, &note)?;
    commit(file, doc.render_bytes(), Some(&before))?;

    let mut stderr = String::new();
    let month = now.get(..7).unwrap_or(&now);
    let log_written = match prepare_event(&now, "released", slug, Some(reason)) {
        Prepared::Refused { offending } => {
            if !cli.json {
                stderr.push_str(&format!(
                    "medha: warning: not logged: text names a credential ({offending}); \
                     refusing to record \"released · {slug}\", nothing appended\n"
                ));
            }
            false
        }
        Prepared::Line { line, .. } => match append_event_locked(project_dir, month, &line) {
            Ok(_) => true,
            Err(_) => {
                if !cli.json {
                    stderr.push_str(&format!(
                        "medha: warning: {slug} was released but not logged\n"
                    ));
                }
                false
            }
        },
    };
    Ok(Report {
        cli,
        target,
        project,
        status: "backlog",
        human: format!("{slug}: backlog (released)"),
        changed: true,
        lesson_recorded: false,
        log_written,
        stderr,
    }
    .finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizing_ignores_case_punctuation_and_spacing() {
        assert_eq!(
            normalize_words("  Title of ADD-EXPORT. "),
            "title of add export"
        );
        assert_eq!(normalize_words("   "), "");
        assert_eq!(normalize_words("a\n b"), "a b");
    }

    #[test]
    fn verdict_tokens() {
        let run = "started 2026-10-09 10:00 · outcome failed · sha:abc1234 · diff:+1";
        assert_eq!(outcome_of(run), Some("failed"));
        assert_eq!(sha_of(run), Some("abc1234"));
        assert_eq!(outcome_of("outcome  budget-stop"), Some("budget-stop"));
        assert_eq!(outcome_of("no verdict here"), None);
        assert_eq!(sha_of("started x"), None);
        assert_eq!(
            hexes_of("commit abc1234, def56789 and nothex1"),
            vec!["abc1234", "def56789"]
        );
    }
}
