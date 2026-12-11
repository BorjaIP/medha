//! `medha archive`: a done task's block moves to the project's `archived.md`
//! and a stub stays in `project.md`, linking back to its section.
//!
//! One lock covers the whole batch. `archived.md` and the log bullet are written
//! before `project.md`, so a crash leaves a duplicate, never a lost task.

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
use crate::verbs::log::{load_log, month_of};
use crate::verbs::{
    VerbOutput, block_of, commit, dir_of, find_project_in_vault, io_failure, is_kebab_slug,
    json_pretty, project_name, read_snapshot, stamp,
};

const HEAD: &str = "\
---
title: Tasks archived
tags: [medha, archive]
---

# Tasks archived

Done tasks that left `project.md` so the board stays a working set. Every block below is the original, verbatim: its run, its trace, its note and what it asked for. Nothing here is ever deleted, and the stub that stays in `project.md` links to its section.
";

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

fn already_archived(text: &str, slug: &str) -> bool {
    let heading = format!("## {slug}");
    text.lines().any(|line| line.trim_end() == heading)
}

fn is_date(word: &str) -> bool {
    let bytes = word.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(at, byte)| at == 4 || at == 7 || byte.is_ascii_digit())
}

fn run_value(block: &str) -> &str {
    block
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("**Run:**"))
        .map_or("", str::trim)
}

fn stub(block: &str, title: &str, slug: &str, now: &str) -> Vec<String> {
    let header = block.lines().next().unwrap_or_default().trim_end();
    let tokens = header.find("#task ").map_or(header, |at| &header[at + 6..]);
    let words: Vec<&str> = run_value(block).split_whitespace().collect();
    let dated = words
        .iter()
        .position(|word| *word == "finished" || *word == "ended")
        .and_then(|at| words.get(at + 1))
        .filter(|word| is_date(word));
    let date = dated
        .or_else(|| words.iter().rev().find(|word| is_date(word)))
        .copied()
        .unwrap_or_else(|| now.get(..10).unwrap_or(now));
    let mut run = format!("  **Run:** finished {date}");
    let carried = words
        .iter()
        .position(|word| *word == "harness")
        .and_then(|at| words.get(at + 1))
        .and_then(|spec| crate::harness::spec(spec))
        .map(|spec| format!("harness {spec}"))
        .or_else(|| {
            words.iter().find_map(|word| {
                word.strip_prefix("harness:")
                    .map(|name| format!("harness:{name}"))
            })
        });
    if let Some(token) = carried {
        run.push_str(&format!(" · {token}"));
    }
    vec![
        format!("- [x] #task {tokens}"),
        format!(
            "  **Title:** {}",
            if title.is_empty() { slug } else { title }
        ),
        run,
        format!("  **Trace:** the whole block, verbatim, is in [[archived#{slug}]]"),
    ]
}

fn section(text: &str, slug: &str, block: &str) -> String {
    let mut out = text.trim_end_matches(['\r', '\n']).to_owned();
    out.push_str(&format!(
        "\n\n## {slug}\n\n{}\n",
        block.trim_end_matches(['\r', '\n'])
    ));
    out
}

/// `slug: title` of what to move, and `slug: reason` of what to leave.
type Picked = (Vec<(String, String)>, Vec<(String, String)>);

fn pick(doc: &Document, archived: &str, requested: &[String]) -> Result<Picked, MedhaError> {
    let mut archive = Vec::new();
    let mut skipped = Vec::new();
    if requested.is_empty() {
        for task in doc.tasks() {
            let Some(slug) = task.slug() else { continue };
            if !(task.checkbox.is_checked() && task.status() == Some("done")) {
                continue;
            }
            if already_archived(archived, slug) {
                skipped.push((slug.to_owned(), "already in archived.md".to_owned()));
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
        if already_archived(archived, slug) {
            return Err(MedhaError::Contract(format!("already archived: {slug}")));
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
    let archived_file = dir.join("archived.md");

    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = (!args.dry_run)
        .then(|| lock::acquire_with(&dir, &options, env))
        .transpose()?;

    let before = read_snapshot(&file)?;
    let mut doc = Document::from_bytes(&before)?;
    let project = project_name(&doc, &dir);
    let archived_before = archived_file
        .is_file()
        .then(|| read_snapshot(&archived_file))
        .transpose()?;
    let archived_text = archived_before
        .as_deref()
        .map(String::from_utf8_lossy)
        .map_or_else(String::new, |text| text.into_owned());
    let (archive, skipped) = pick(&doc, &archived_text, &requested)?;

    let mut redacted = Vec::new();
    if !args.dry_run && !archive.is_empty() {
        let mut text = if archived_before.is_some() {
            archived_text
        } else {
            HEAD.to_owned()
        };
        for (slug, title) in &archive {
            let (lines, block) = {
                let task = doc.require_task(slug)?;
                let block = task.span.slice(doc.render()).to_owned();
                (stub(&block, title, slug, &now), block)
            };
            let (block, changed) = secrets::redact_block(&block);
            if changed {
                redacted.push(slug.clone());
            }
            doc.stub_task(slug, &lines)?;
            text = section(&text, slug, &block);
        }
        commit(&archived_file, text.as_bytes(), archived_before.as_deref())?;

        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs).map_err(|err| io_failure(&logs, &err))?;
        let (log_before, mut log_doc) = load_log(&log_file, month)?;
        for (slug, _) in &archive {
            log_doc.append_log_event(&format!("- {now} · archived · {slug}"))?;
        }
        commit(&log_file, log_doc.render_bytes(), log_before.as_deref())?;

        commit(&file, doc.render_bytes(), Some(&before))?;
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
            text.push_str(&format!("Archived: {}\n", archived_file.display()));
        }
        text
    };
    Ok(VerbOutput::new(stdout, stderr))
}
