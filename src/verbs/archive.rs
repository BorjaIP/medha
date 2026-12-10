//! `medha archive`: the done tasks of a project, with their blocks, move to the month log.
//!
//! Nothing is deleted. One lock covers the whole batch; the log is written before
//! `project.md`, as in `medha log archive`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::cli::{ArchiveArgs, Cli};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::secrets;
use crate::verbs::log::{archived_this_month, commit_moved, load_log, month_of};
use crate::verbs::{
    VerbOutput, block_of, dir_of, find_project_in_vault, is_kebab_slug, json_pretty, project_name,
    read_snapshot, stamp,
};

fn project_file(
    cli: &Cli,
    project: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, MedhaError> {
    let direct = Path::new(project);
    if project.ends_with(".md") || direct.is_file() {
        return Ok(direct.to_path_buf());
    }
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    find_project_in_vault(&vault, project)
}

/// `slug: title` of what to move, and `slug: reason` of what to leave.
type Picked = (Vec<(String, String)>, Vec<(String, String)>);

fn pick(
    doc: &Document,
    log: &Document,
    requested: &[String],
    month: &str,
) -> Result<Picked, MedhaError> {
    let mut archive = Vec::new();
    let mut skipped = Vec::new();
    if requested.is_empty() {
        for task in doc.tasks() {
            let Some(slug) = task.slug() else { continue };
            if !(task.checkbox.is_checked() && task.status() == Some("done")) {
                continue;
            }
            if archived_this_month(log, slug) {
                skipped.push((slug.to_owned(), format!("already archived in {month}")));
            } else {
                archive.push((
                    slug.to_owned(),
                    block_of(task, &BlockKind::Title).to_owned(),
                ));
            }
        }
        return Ok((archive, skipped));
    }
    for slug in requested {
        let task = doc
            .find_task(slug)?
            .ok_or_else(|| MedhaError::Conflict(format!("task not found: {slug}")))?;
        if !(task.checkbox.is_checked() && task.status() == Some("done")) {
            return Err(MedhaError::Conflict(format!("task is not done: {slug}")));
        }
        if archived_this_month(log, slug) {
            return Err(MedhaError::Contract(format!(
                "already archived in {month}: {slug}"
            )));
        }
        archive.push((slug.clone(), block_of(task, &BlockKind::Title).to_owned()));
    }
    Ok((archive, skipped))
}

/// # Errors
/// The [`MedhaError`] of whichever contract the call broke.
pub fn run(
    cli: &Cli,
    args: &ArchiveArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let mut requested: Vec<String> = Vec::new();
    for slug in &args.slugs {
        if !is_kebab_slug(slug) {
            return Err(MedhaError::Usage(format!("invalid slug \"{slug}\"")));
        }
        if !requested.contains(slug) {
            requested.push(slug.clone());
        }
    }
    let file = project_file(cli, &args.project, env)?;
    if !file.is_file() {
        return Err(MedhaError::Usage(format!("cannot read {}", file.display())));
    }
    let dir = dir_of(&file);
    let now = stamp(clock);
    let month = month_of(&now);
    let log_file = dir.join("logs").join(format!("{month}.md"));

    let options = LockOptions::from_env(env, cli.wait.as_deref(), "medha archive")?;
    let _guard = (!args.dry_run)
        .then(|| lock::acquire_with(&dir, &options, clock, env))
        .transpose()?;

    let before = read_snapshot(&file)?;
    let mut doc = Document::from_bytes(&before)?;
    let project = project_name(&doc, &dir);
    let (log_before, mut log_doc) = load_log(&log_file, month)?;
    let (archive, skipped) = pick(&doc, &log_doc, &requested, month)?;

    let mut redacted = Vec::new();
    if !args.dry_run && !archive.is_empty() {
        for (slug, _) in &archive {
            let raw = doc.remove_task(slug)?;
            let (block, changed) = secrets::redact_block(&raw);
            if changed {
                redacted.push(slug.clone());
            }
            log_doc.append_archived_task(&now, slug, &block)?;
        }
        commit_moved(
            &log_file,
            (&log_doc, log_before.as_deref()),
            &file,
            (&doc, &before),
        )?;
    }

    let mut stderr = String::new();
    if !cli.json {
        for slug in &redacted {
            stderr.push_str(&format!(
                "medha: warning: redacted a secret in the archived block of \"{slug}\"\n"
            ));
        }
    }
    let stdout = if cli.json {
        let pairs = |list: &[(String, String)], key: &str| {
            list.iter()
                .map(|(slug, other)| json!({"slug": slug, key: other}))
                .collect::<Vec<_>>()
        };
        json_pretty(&json!({
            "archived": pairs(&archive, "title"),
            "dry_run": args.dry_run,
            "log_file": log_file.display().to_string(),
            "project": project,
            "redacted": redacted,
            "skipped": pairs(&skipped, "reason"),
        }))
    } else {
        let mut text = if archive.is_empty() {
            format!("No done tasks to archive in {project}.\n")
        } else {
            let verb = if args.dry_run {
                "Would archive"
            } else {
                "Archived"
            };
            let mut text = format!("{verb} {} task(s) from {project}:\n", archive.len());
            for (slug, title) in &archive {
                text.push_str(&format!("  - {slug}: {title}\n"));
            }
            text
        };
        if !skipped.is_empty() {
            text.push_str(&format!("Skipped {}:\n", skipped.len()));
            for (slug, reason) in &skipped {
                text.push_str(&format!("  - {slug} ({reason})\n"));
            }
        }
        if !archive.is_empty() {
            text.push_str(&format!("Logs: {}\n", dir.join("logs").display()));
        }
        text
    };
    Ok(VerbOutput::new(stdout, stderr))
}
