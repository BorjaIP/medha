use std::ffi::OsString;

use serde_json::json;

use crate::cli::{BlockArgs, Cli};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::text_safety::safe_text;
use crate::verbs::done::normalize_words;
use crate::verbs::{
    Target, VerbOutput, block_of, commit, json_pretty, one_line, project_name, read_snapshot,
    resolve_target,
};

pub(super) enum Policy {
    BacklogOnly,
    Normal,
    Force,
}

pub fn run(
    cli: &Cli,
    args: &BlockArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    run_with(cli, args, env, false)
}

pub(crate) fn run_with(
    cli: &Cli,
    args: &BlockArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
    finalizing: bool,
) -> Result<VerbOutput, MedhaError> {
    let Some(reason) = args
        .reason
        .as_deref()
        .map(|text| one_line(text, false))
        .filter(|text| !text.is_empty())
    else {
        return Err(MedhaError::Usage(
            "--reason is required: say why the task cannot continue".to_owned(),
        ));
    };

    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let policy = if args.force {
        Policy::Force
    } else {
        Policy::Normal
    };
    apply(cli, &target, &reason, policy, env, finalizing)
}

pub(super) fn apply(
    cli: &Cli,
    target: &Target,
    reason: &str,
    policy: Policy,
    env: &dyn Fn(&str) -> Option<OsString>,
    finalizing: bool,
) -> Result<VerbOutput, MedhaError> {
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire(project_dir, &options, env, finalizing)?;

    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let status = doc
        .find_task(slug)?
        .ok_or_else(|| MedhaError::Usage(format!("task not found: {slug}")))?
        .status()
        .ok_or_else(|| MedhaError::Contract(format!("{slug} has no status:: field")))?
        .to_owned();
    let project = project_name(&doc, project_dir);

    let refusal = match policy {
        Policy::BacklogOnly if status != "backlog" => Some("task left the backlog".to_owned()),
        Policy::Normal if status == "done" => Some(format!(
            "{slug} is done: blocking it would hide that it was closed (--force blocks it anyway)"
        )),
        _ => None,
    };
    if let Some(reason) = refusal {
        return Err(MedhaError::Contract(reason));
    }

    let note = format!("blocked: {}", safe_text(reason));
    let current = block_of(doc.require_task(slug)?, &BlockKind::Note).to_owned();
    let value = if current.is_empty() {
        note
    } else if normalize_words(&current).contains(&normalize_words(&note)) {
        current
    } else {
        format!("{current} · {note}")
    };
    let status_changed = doc.set_status(slug, "blocked")?;
    let note_changed = doc.upsert_block(slug, BlockKind::Note, &value)?;
    let changed = status_changed || note_changed;
    if changed {
        commit(file, doc.render_bytes(), Some(&before))?;
    }

    let stdout = if cli.json {
        json_pretty(&json!({
            "changed": changed,
            "path": file.display().to_string(),
            "project": project,
            "slug": slug,
            "status": "blocked",
        }))
    } else if changed {
        format!("{slug}: blocked\n")
    } else {
        format!("{slug}: already blocked\n")
    };
    Ok(VerbOutput::new(stdout, String::new()))
}
