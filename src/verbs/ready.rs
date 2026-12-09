//! `medha ready`: the tasks an agent may start now (read-only).
//!
//! Replaces `ready` in `src/medha/cli.py` and `board.ready_tasks`: backlog, owned by
//! the agent, every `blocked_by::` task settled and no `external:` blocker. Ordered by
//! priority, then project, then position in the file. No lock, nothing written.

use std::ffi::OsString;

use serde_json::json;

use crate::cli::{Cli, ReadyArgs};
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, TaskBlock};
use crate::verbs::{
    VerbOutput, block_of, field_of, find_project_in_vault, json_pretty, priority_rank,
    project_entries, read_snapshot, slug_in_vault, split_blockers, task_table, waiting_on,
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

/// The backlog tasks of `doc` an agent may start now, in file order. A task that names a
/// missing slug is lint's to report, not ready; waiting on the world is not waiting on this agent.
pub(crate) fn ready_tasks(doc: &Document) -> Vec<&TaskBlock> {
    doc.tasks()
        .iter()
        .filter(|task| {
            field_of(task, "status") == "backlog"
                && field_of(task, "owner") == "agent"
                && waiting_on(doc, task).is_empty()
        })
        .collect()
}

/// The first of `ready_tasks` by priority, then position in the file.
pub(crate) fn next_ready(doc: &Document) -> Option<&TaskBlock> {
    ready_tasks(doc)
        .into_iter()
        .min_by_key(|task| (priority_rank(field_of(task, "priority")), task.header_line))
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
        for task in ready_tasks(&doc) {
            let (needs, outside) = split_blockers(task);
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
