//! `medha track`: the work at hand is a task, and the task is started.
//!
//! With no argument it only reads the board. With one it finds the open task (by slug or by
//! title), or creates it, and starts it under the same vault lock, so a refusal (the review
//! cap, a blocker) leaves nothing behind. The start is `verbs::start::begin`, the baseline
//! included.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::cli::{Cli, TrackArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, NewTask};
use crate::lock::{self, LockOptions};
use crate::text_safety::safe_text;
use crate::verbs::done::normalize_words;
use crate::verbs::log::{Prepared, append_event_locked, prepare_event};
use crate::verbs::ready::next_ready;
use crate::verbs::start::{Begin, begin, required_reason};
use crate::verbs::{
    VerbOutput, block_of, collapse, commit, dir_of, field_of, find_project_in_vault,
    frontmatter_value, git_output, is_kebab_slug, json_pretty, one_line, project_entries,
    project_name, read_snapshot, resolve_repo_dir, slugify, stamp, task_table, waiting_on,
};

const OPEN: [&str; 4] = ["backlog", "in-progress", "review", "blocked"];

/// The project whose `repo:` resolves to the git toplevel of the working directory.
fn infer_project(
    vault: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, MedhaError> {
    let hint = "pass --project <SLUG>";
    let top = std::env::current_dir()
        .ok()
        .and_then(|cwd| git_output(&cwd, &["rev-parse", "--show-toplevel"]))
        .and_then(|top| std::fs::canonicalize(top).ok())
        .ok_or_else(|| MedhaError::Usage(format!("not inside a git repository; {hint}")))?;
    let mut hits = Vec::new();
    for (_, file) in project_entries(vault)? {
        let doc = Document::from_bytes(&read_snapshot(&file)?)?;
        let repo = frontmatter_value(&doc, "repo").unwrap_or("");
        let here =
            resolve_repo_dir(&file, repo, env).and_then(|dir| std::fs::canonicalize(dir).ok());
        if here.as_deref() == Some(top.as_path()) {
            hits.push(file);
        }
    }
    match <[PathBuf; 1]>::try_from(hits) {
        Ok([file]) => Ok(file),
        Err(hits) if hits.is_empty() => Err(MedhaError::Usage(format!(
            "no project declares repo: {}; {hint}",
            top.display()
        ))),
        Err(_) => Err(MedhaError::Usage(format!(
            "more than one project declares repo: {}; {hint}",
            top.display()
        ))),
    }
}

/// `started <now> · ended · repo <path> · branch <name>` when the project's repository is here
/// (`docs/protocol.md`, the Run line), else what `medha start` writes.
fn default_run(
    file: &Path,
    doc: &Document,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> String {
    let repo = resolve_repo_dir(file, frontmatter_value(doc, "repo").unwrap_or(""), env);
    let branch = repo
        .as_deref()
        .and_then(|dir| git_output(dir, &["rev-parse", "--abbrev-ref", "HEAD"]));
    match (repo, branch) {
        (Some(dir), Some(branch)) => safe_text(&format!(
            "started {now} · ended · repo {} · branch {branch}",
            dir.display()
        )),
        _ => format!("started {now}"),
    }
}

/// Best-effort history lines, under a lock of their own: the one the ledger write held is gone.
fn log_events(
    project_dir: &Path,
    now: &str,
    slug: &str,
    events: &[(&str, Option<&str>)],
    options: &LockOptions,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> bool {
    let Ok(_guard) = lock::acquire_with(project_dir, options, clock, env) else {
        return false;
    };
    let month = now.get(..7).unwrap_or(now);
    let mut logged = true;
    for (event, text) in events {
        logged &= match prepare_event(now, event, slug, *text) {
            Prepared::Line { line, .. } => append_event_locked(project_dir, month, &line).is_ok(),
            Prepared::Refused { .. } => false,
        };
    }
    logged
}

/// # Errors
/// The [`MedhaError`] of whichever contract the call broke.
pub fn run(
    cli: &Cli,
    args: &TrackArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let file = match args.project.as_deref() {
        Some(project) => find_project_in_vault(&vault, project)?,
        None => infer_project(&vault, env)?,
    };
    match args.what.as_deref().map(collapse) {
        None => inspect(cli, &file),
        Some(what) if what.is_empty() => Err(MedhaError::Usage("what is empty".to_owned())),
        Some(what) => track(cli, args, &what, &file, clock, env),
    }
}

fn inspect(cli: &Cli, file: &Path) -> Result<VerbOutput, MedhaError> {
    let doc = Document::from_bytes(&read_snapshot(file)?)?;
    let next = next_ready(&doc).map(|task| field_of(task, "slug"));
    let stdout = if cli.json {
        json_pretty(&json!({
            "action": "inspect",
            "created": false,
            "next_ready": next,
            "old_status": null,
            "path": file.display().to_string(),
            "project": project_name(&doc, &dir_of(file)),
            "slug": null,
            "status": null,
        }))
    } else {
        let open: Vec<(&str, &str, &str)> = doc
            .tasks()
            .iter()
            .filter(|task| OPEN.contains(&field_of(task, "status")))
            .map(|task| {
                (
                    field_of(task, "status"),
                    field_of(task, "slug"),
                    block_of(task, &BlockKind::Title),
                )
            })
            .collect();
        format!(
            "{}next: {}\n",
            task_table(&open),
            next.unwrap_or("nothing ready")
        )
    };
    Ok(VerbOutput::new(stdout, String::new()))
}

#[allow(clippy::too_many_lines)]
fn track(
    cli: &Cli,
    args: &TrackArgs,
    what: &str,
    file: &Path,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    if let Some(slug) = &args.slug
        && !is_kebab_slug(slug)
    {
        return Err(MedhaError::Usage(format!(
            "slug must be kebab-case: {slug}"
        )));
    }
    let override_reason = required_reason(args.override_wip.as_ref(), "--override-wip", false)?;
    let waiver = required_reason(args.no_baseline.as_ref(), "--no-baseline", true)?;
    let project_dir = dir_of(file);
    let now = stamp(clock);
    let options = LockOptions::from_env(env, cli.wait.as_deref(), "medha track")?;

    let guard = lock::acquire_with(&project_dir, &options, clock, env)?;
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;

    let key = args.slug.as_deref().unwrap_or(what);
    let wanted = normalize_words(what);
    let matched = doc
        .tasks()
        .iter()
        .find(|task| {
            field_of(task, "status") != "done"
                && (field_of(task, "slug") == key
                    || normalize_words(block_of(task, &BlockKind::Title)) == wanted)
        })
        .map(|task| field_of(task, "slug").to_owned());
    let created = matched.is_none();
    let slug = match matched {
        Some(slug) => slug,
        None => {
            let slug = args.slug.clone().unwrap_or_else(|| slugify(what));
            if !is_kebab_slug(&slug) {
                return Err(MedhaError::Usage(format!(
                    "cannot derive a slug from '{what}'; give --slug"
                )));
            }
            doc.insert_task(&NewTask {
                owner: "agent".to_owned(),
                status: "backlog".to_owned(),
                priority: args.priority.clone().unwrap_or_else(|| "medium".to_owned()),
                task_type: args.task_type.clone().unwrap_or_else(|| "chore".to_owned()),
                slug: slug.clone(),
                extra_fields: Vec::new(),
                blocks: vec![(BlockKind::Title, safe_text(what))],
            })?;
            slug
        }
    };

    let old_status = field_of(doc.require_task(&slug)?, "status").to_owned();
    let mut stderr = String::new();
    let mut events: Vec<(&str, Option<&str>)> = Vec::new();
    let kind = format!("agent/{}", args.task_type.as_deref().unwrap_or("chore"));
    if created {
        events.push(("created", Some(&kind)));
    }
    let new_status = if args.no_start {
        if created {
            commit(file, doc.render_bytes(), Some(&before))?;
        }
        drop(guard);
        old_status.clone()
    } else {
        if old_status != "in-progress" {
            let waiting = waiting_on(&doc, doc.require_task(&slug)?);
            if !waiting.is_empty() {
                return Err(MedhaError::Contract(format!(
                    "task '{slug}' is waiting on: {}; start or close them first",
                    waiting.join(", ")
                )));
            }
            events.push(("run-started", None));
        }
        let run_body = args
            .run
            .as_deref()
            .map(|body| safe_text(&one_line(body, false)))
            .filter(|body| !body.is_empty())
            .unwrap_or_else(|| default_run(file, &doc, &now, env));
        let began = begin(
            &Begin {
                file,
                project_dir: &project_dir,
                slug: &slug,
                before: &before,
                run_body: &run_body,
                override_reason: override_reason.as_deref(),
                waiver: waiver.as_deref(),
                quiet: cli.json,
                now: &now,
                options: &options,
            },
            &mut doc,
            guard,
            clock,
            env,
        )?;
        stderr = began.stderr;
        "in-progress".to_owned()
    };
    if !events.is_empty()
        && !log_events(&project_dir, &now, &slug, &events, &options, clock, env)
        && !cli.json
    {
        stderr.push_str(&format!(
            "medha: warning: {slug} was tracked but not logged\n"
        ));
    }

    let next = next_ready(&doc).map(|task| field_of(task, "slug"));
    let stdout = if cli.json {
        json_pretty(&json!({
            "action": if created { "created" } else { "matched" },
            "created": created,
            "next_ready": next,
            "old_status": old_status,
            "path": file.display().to_string(),
            "project": project_name(&doc, &project_dir),
            "slug": slug,
            "status": new_status,
        }))
    } else {
        format!(
            "tracking: {slug} ({old_status} -> {new_status})\ncreated: {}\nnext: {}\n",
            if created { slug.as_str() } else { "none" },
            next.unwrap_or("nothing ready")
        )
    };
    Ok(VerbOutput::new(stdout, stderr))
}
