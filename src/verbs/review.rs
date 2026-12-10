use std::ffi::OsString;

use serde_json::json;

use crate::cli::{Cli, ReviewArgs};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::text_safety::safe_text;
use crate::verbs::done::normalize_words;
use crate::verbs::{
    VerbOutput, block_of, commit, json_pretty, one_line, project_name, read_snapshot,
    resolve_target,
};

pub fn run(
    cli: &Cli,
    args: &ReviewArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let trace = args
        .trace
        .as_ref()
        .map(|text| one_line(text, false))
        .filter(|text| !text.is_empty());
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(project_dir, &options, env)?;

    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let status = doc
        .find_task(slug)?
        .ok_or_else(|| MedhaError::Usage(format!("task not found: {slug}")))?
        .status()
        .ok_or_else(|| MedhaError::Contract(format!("{slug} has no status:: field")))?
        .to_owned();

    let mut changed = match status.as_str() {
        "review" => false,
        "backlog" | "in-progress" => doc.set_status(slug, "review")?,
        other => {
            return Err(MedhaError::Contract(format!(
                "{slug} cannot move to review from status {other}"
            )));
        }
    };

    if let Some(trace) = &trace {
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
        changed |= doc.upsert_block(slug, BlockKind::Trace, &value)?;
    }
    if changed {
        commit(file, doc.render_bytes(), Some(&before))?;
    }

    let stdout = if cli.json {
        json_pretty(&json!({
            "changed": changed,
            "path": file.display().to_string(),
            "project": project_name(&doc, project_dir),
            "slug": slug,
            "status": "review",
        }))
    } else if status != "review" {
        format!("{slug}: review\n")
    } else if changed {
        format!("{slug}: review (trace updated)\n")
    } else {
        format!("{slug}: already in review\n")
    };
    Ok(VerbOutput::new(stdout, String::new()))
}
