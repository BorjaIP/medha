//! `medha ready`: the tasks an agent may start now (read-only).
//!
//! Replaces `ready` in `src/medha/cli.py` and `board.ready_tasks`: backlog, owned by
//! the agent, every `blocked_by::` task settled and no `external:` blocker. Ordered by
//! priority, then project, then position in the file. No lock, nothing written.

use std::collections::HashMap;
use std::ffi::OsString;

use serde_json::json;

use crate::cli::{Cli, ReadyArgs};
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::{
    VerbOutput, block_of, blocker_satisfied, field_of, find_project_in_vault, json_pretty,
    priority_rank, project_entries, read_snapshot, slug_in_vault, split_blockers, task_table,
};

struct Ready {
    rank: u8,
    project: String,
    line: usize,
    json: serde_json::Value,
    status: String,
    slug: String,
    title: String,
}

/// # Errors
/// [`MedhaError::Usage`] for an unknown project, an unlisted vault or a symlink
/// escape; [`MedhaError::Contract`] for a ledger that is not UTF-8 text.
pub fn run(
    cli: &Cli,
    args: &ReadyArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let entries = match args.project.as_deref() {
        Some(project) => {
            let file = find_project_in_vault(&vault, project)?;
            let folder = file
                .parent()
                .and_then(|dir| dir.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            vec![(folder, file)]
        }
        None => project_entries(&vault)?,
    };
    let mut ready: Vec<Ready> = Vec::new();
    for (folder, file) in entries {
        let doc = Document::from_bytes(&read_snapshot(&file)?)?;
        let project = slug_in_vault(&doc, &folder);
        let by_slug: HashMap<&str, _> = doc
            .tasks()
            .iter()
            .map(|task| (field_of(task, "slug"), task))
            .collect();
        for task in doc.tasks() {
            if field_of(task, "status") != "backlog" || field_of(task, "owner") != "agent" {
                continue;
            }
            let (needs, outside) = split_blockers(task);
            // A task that names a missing slug is lint's to report, not ready.
            let unmet = needs.iter().any(|slug| {
                !by_slug
                    .get(slug.as_str())
                    .is_some_and(|b| blocker_satisfied(b))
            });
            // Waiting on the world is not waiting on this agent.
            if unmet || !outside.is_empty() {
                continue;
            }
            let title = block_of(task, &BlockKind::Title).to_owned();
            ready.push(Ready {
                rank: priority_rank(field_of(task, "priority")),
                project: project.clone(),
                line: task.header_line,
                status: "backlog".to_owned(),
                slug: field_of(task, "slug").to_owned(),
                json: json!({
                    "acceptance": block_of(task, &BlockKind::Acceptance),
                    "blocked_by": needs.iter().cloned()
                        .chain(outside.iter().map(|name| format!("external:{name}")))
                        .collect::<Vec<_>>(),
                    "description": block_of(task, &BlockKind::Description),
                    "milestone": field_of(task, "milestone"),
                    "owner": "agent",
                    "priority": field_of(task, "priority"),
                    "project": project,
                    "slug": field_of(task, "slug"),
                    "status": "backlog",
                    "title": title,
                    "type": field_of(task, "type"),
                }),
                title,
            });
        }
    }
    ready.sort_by(|a, b| (a.rank, &a.project, a.line).cmp(&(b.rank, &b.project, b.line)));
    let stdout = if cli.json {
        json_pretty(&ready.iter().map(|r| r.json.clone()).collect::<Vec<_>>())
    } else {
        let view: Vec<(&str, &str, &str)> = ready
            .iter()
            .map(|r| (r.status.as_str(), r.slug.as_str(), r.title.as_str()))
            .collect();
        task_table(&view)
    };
    Ok(VerbOutput::new(stdout, String::new()))
}
