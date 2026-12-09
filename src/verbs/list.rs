//! `medha list`: every task of one project or of the whole vault (read-only).
//!
//! Replaces `list` in `src/medha/cli.py` and `board.list_tasks`. No lock, nothing written.

use std::ffi::OsString;
use std::path::PathBuf;

use serde_json::json;

use crate::cli::{Cli, ListArgs};
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::{
    VerbOutput, block_of, field_of, find_project_in_vault, json_pretty, project_entries,
    project_for_repo, read_snapshot, slug_in_vault, task_table,
};

/// The `project.md` files the filters narrow the vault to, with their folder names.
fn selected(
    vault: &std::path::Path,
    args: &ListArgs,
) -> Result<Vec<(String, PathBuf)>, MedhaError> {
    let by_repo = match args.repo.as_deref() {
        Some(repo) => Some(project_for_repo(vault, repo)?.ok_or_else(|| {
            MedhaError::Usage(format!(
                "no project in {} declares repo: {repo} (add 'repo: {repo}' to its project.md frontmatter)",
                vault.join("medha").display()
            ))
        })?),
        None => None,
    };
    let by_name = match args.project.as_deref() {
        Some(project) => Some(find_project_in_vault(vault, project)?),
        None => None,
    };
    let file = match (by_repo, by_name) {
        (Some((_, from_repo)), Some(from_name)) if from_repo != from_name => {
            return Err(MedhaError::Usage(
                "--project and --repo name different projects".to_owned(),
            ));
        }
        (Some((_, file)), _) | (None, Some(file)) => file,
        (None, None) => return project_entries(vault),
    };
    let folder = file
        .parent()
        .and_then(|dir| dir.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(vec![(folder, file)])
}

/// # Errors
/// [`MedhaError::Usage`] for an unknown project or repo, an unlisted vault or a
/// symlink escape; [`MedhaError::Contract`] for a ledger that is not UTF-8 text.
pub fn run(
    cli: &Cli,
    args: &ListArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let waiting = args.waiting_on.as_deref();
    let mut rows: Vec<serde_json::Value> = Vec::new();
    let mut table: Vec<(String, String, String)> = Vec::new();
    for (folder, file) in selected(&vault, args)? {
        let doc = Document::from_bytes(&read_snapshot(&file)?)?;
        let project = slug_in_vault(&doc, &folder);
        for task in doc.tasks() {
            let status = match field_of(task, "status") {
                "" => "unknown",
                status => status,
            };
            if args
                .status
                .as_deref()
                .is_some_and(|wanted| wanted != status)
            {
                continue;
            }
            // "Waiting on me" is every task in review, whoever owns it: an agent's
            // task in review is the person's move (docs/protocol.md, review).
            if waiting == Some("me") && status != "review" {
                continue;
            }
            let title = block_of(task, &BlockKind::Title);
            let mut row = json!({
                "owner": field_of(task, "owner"),
                "priority": field_of(task, "priority"),
                "project": project,
                "slug": field_of(task, "slug"),
                "status": status,
                "title": title,
                "type": field_of(task, "type"),
            });
            if let (Some(who), Some(map)) = (waiting, row.as_object_mut()) {
                map.insert("waiting_on".to_owned(), json!(who));
            }
            rows.push(row);
            table.push((
                status.to_owned(),
                field_of(task, "slug").to_owned(),
                title.to_owned(),
            ));
        }
    }
    let stdout = if cli.json {
        json_pretty(&rows)
    } else {
        let view: Vec<(&str, &str, &str)> = table
            .iter()
            .map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str()))
            .collect();
        task_table(&view)
    };
    Ok(VerbOutput::new(stdout, String::new()))
}
