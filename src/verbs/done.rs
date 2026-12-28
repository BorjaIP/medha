mod close;
mod git;
mod lesson;
mod merged;
mod release;
mod reopen;
mod runline;

use std::ffi::OsString;
use std::path::Path;

use serde_json::json;

use crate::cli::{Cli, DoneArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::verbs::verify::{run_is_open, with_ended};
use crate::verbs::{Target, VerbOutput, commit, io_failure, json_pretty, one_line, resolve_target};

pub(crate) use git::{has_origin_main, on_main, verdict_is_stale};
pub(crate) use lesson::{landing_refusals, lesson_refusal};
pub use runline::normalize_words;
pub(crate) use runline::{hexes_of, sha_of};

pub(super) struct Snapshot {
    pub(super) status: String,
    pub(super) owner: String,
    pub(super) checked: bool,
    pub(super) title: String,
    pub(super) trace: Option<String>,
    pub(super) run: Option<String>,
}

pub(super) fn snapshot(doc: &Document, slug: &str) -> Result<Snapshot, MedhaError> {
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

pub(super) struct Report<'a> {
    pub(super) cli: &'a Cli,
    pub(super) target: &'a Target,
    pub(super) project: String,
    pub(super) status: &'a str,
    pub(super) human: String,
    pub(super) changed: bool,
    pub(super) lesson_recorded: bool,
    pub(super) log_written: bool,
    pub(super) stderr: String,
}

impl Report<'_> {
    pub(super) fn finish(self) -> VerbOutput {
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
    if args.merged.is_some()
        && (flag.is_some() || args.trace.is_some() || args.run.is_some() || args.force)
    {
        return Err(MedhaError::Usage(
            "--merged cannot be combined with --reopen, --release, --trace, --run or --force"
                .to_owned(),
        ));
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
        (Some(reason), _) => reopen::reopen_task(cli, &target, &reason, clock),
        (None, Some(reason)) => release::release_task(cli, &target, &reason, clock),
        (None, None) => close::close_task(cli, args, &target, clock, env),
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

pub(super) fn optional_text(raw: Option<&String>, tabs_too: bool) -> Option<String> {
    raw.map(|text| one_line(text, tabs_too))
        .filter(|text| !text.is_empty())
}

pub(crate) fn end_open_run(doc: &mut Document, slug: &str, now: &str) -> Result<(), MedhaError> {
    let open = doc
        .require_task(slug)?
        .last_block(&BlockKind::Run)
        .map(|block| block.value.clone())
        .filter(|run| run_is_open(run));
    if let Some(run) = open {
        doc.upsert_last_block(slug, BlockKind::Run, &with_ended(&run, now))?;
    }
    Ok(())
}
