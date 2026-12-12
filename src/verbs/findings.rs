//! `medha findings`: the findings of a pull request's review, written into one
//! Markdown file beside the project note.
//!
//! PR-Agent publishes its review as one persistent issue comment, not as review
//! objects, so `pulls/N/reviews` and `pulls/N/comments` are empty. The marker a
//! comment carries is configuration (`review:` in `config.md`), so a human's
//! report or another agent's takes the same path through `--body-file`.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::Args;
use serde_json::json;

use crate::cli::Cli;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::lock::{self, LockOptions};
use crate::verbs::{VerbOutput, commit, io_failure, json_pretty, read_snapshot, resolve_target};

mod comment;
mod forge;
mod gate;

use comment::{Row, disposition_ok, findings_of, id_of, render, rows_of};
use forge::{marker_of, repo_slug, review_body};
pub(crate) use gate::{open_in, prs_in_task};

/// `medha findings <project.md> <slug> --pr <N> [--body-file <path>]`.
#[derive(Debug, Args)]
pub struct FindingsArgs {
    /// `<project.md>` (then SLUG follows), or SLUG when --project is given.
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    /// The task slug (positional form).
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    /// Project folder under `<vault>/medha/`.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// The pull request whose review is read.
    #[arg(long, value_name = "N")]
    pub pr: u64,
    /// Read the review body from this file instead of asking the forge.
    #[arg(long = "body-file", value_name = "PATH")]
    pub body_file: Option<PathBuf>,
}

/// # Errors
/// [`MedhaError::Usage`] for a bad invocation, [`MedhaError::Contract`] when the
/// forge has no review comment this verb can read, [`MedhaError::Failure`] when
/// `gh` or a file fails.
pub fn run(
    cli: &Cli,
    args: &FindingsArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&target.project_dir, &options, env)?;
    let before = read_snapshot(&target.file)?;
    let doc = Document::from_bytes(&before)?;
    if doc.find_task(&target.slug)?.is_none() {
        return Err(MedhaError::Usage(format!(
            "task not found: {}",
            target.slug
        )));
    }
    let body = match &args.body_file {
        Some(path) => {
            let bytes = std::fs::read(path).map_err(|err| {
                MedhaError::Usage(format!("--body-file: {}: {err}", path.display()))
            })?;
            String::from_utf8_lossy(&bytes).into_owned()
        }
        None => {
            let repo = repo_slug(&target.file, &doc, env).map_err(MedhaError::Contract)?;
            let marker = marker_of(env);
            review_body(&repo, args.pr, &marker)?.ok_or_else(|| {
                MedhaError::Contract(format!(
                    "no comment on PR #{} carries the marker '{marker}'",
                    args.pr
                ))
            })?
        }
    };

    let path = gate::file_of(&target.project_dir, args.pr);
    let existing = std::fs::read(&path).ok();
    let previous = rows_of(
        &existing
            .as_deref()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .unwrap_or_default(),
    );
    let rows: Vec<Row> = findings_of(&body)
        .into_iter()
        .map(|text| {
            let id = id_of(&text);
            let disposition = previous
                .iter()
                .find(|row| row.id == id)
                .and_then(|row| row.disposition.clone());
            Row {
                id,
                text,
                disposition,
            }
        })
        .collect();
    let open = rows
        .iter()
        .filter(|row| {
            row.disposition
                .as_deref()
                .is_none_or(|raw| !disposition_ok(raw))
        })
        .count();
    let after = render(args.pr, &rows, open);
    if existing
        .as_deref()
        .map(|bytes| bytes != after.as_bytes())
        .unwrap_or(true)
    {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|err| io_failure(dir, &err))?;
        }
        commit(&path, after.as_bytes(), existing.as_deref())?;
    }

    let stdout = if cli.json {
        json_pretty(&json!({
            "findings": rows.len(),
            "open": open,
            "path": path.display().to_string(),
            "pr": args.pr,
        }))
    } else {
        format!(
            "{} findings · {} undecided\n{}\n",
            rows.len(),
            open,
            path.display()
        )
    };
    Ok(VerbOutput::new(stdout, String::new()))
}
