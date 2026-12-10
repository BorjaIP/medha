//! `medha index`: a deterministic, read-only digest of one `project.md`.
//!
//! Replaces `scripts/medha-index.sh`. It reads the given file only, never
//! `logs/`, takes no lock and writes nothing.

use chrono::NaiveDateTime;
use serde_json::json;

use crate::cli::{Cli, IndexArgs};
use crate::clock::{self, Clock};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, TaskBlock};
use crate::verbs::{VerbOutput, frontmatter_value, json_pretty};

const STATUSES: [&str; 5] = ["backlog", "in-progress", "review", "done", "blocked"];

/// `started <YYYY-MM-DD HH:MM>`: the 16 characters after `started `, when they
/// are a real stamp.
fn started_stamp(run: &str) -> Option<(String, NaiveDateTime)> {
    let rest = run.strip_prefix("started")?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let text: String = rest
        .trim_start_matches([' ', '\t'])
        .chars()
        .take(16)
        .collect();
    NaiveDateTime::parse_from_str(&text, clock::FORMAT)
        .ok()
        .map(|parsed| (text, parsed))
}

/// The link text of the first Markdown link, else the part before the first
/// ` · `, else the whole value.
fn trace_summary(value: &str) -> String {
    for (open, _) in value.match_indices('[') {
        let after = &value[open + 1..];
        if let Some(close) = after.find(']')
            && after[close + 1..].starts_with('(')
        {
            return after[..close].to_owned();
        }
    }
    match value.find(" · ") {
        Some(at) => value[..at].to_owned(),
        None => value.to_owned(),
    }
}

fn field<'a>(task: &'a TaskBlock, key: &str) -> &'a str {
    task.field(key).map_or("", |f| f.value.as_str())
}

fn block<'a>(task: &'a TaskBlock, kind: &BlockKind) -> &'a str {
    task.block(kind).map_or("", |b| b.value.as_str())
}

/// What `medha index` and `medha daily` read from one project note.
#[derive(Default)]
pub struct Digest {
    pub project: String,
    pub total: usize,
    pub counts: [usize; 5],
    pub me: usize,
    pub agent: usize,
    /// `[slug, owner, priority, title, trace]`
    pub review: Vec<[String; 5]>,
    /// `[slug, owner, priority, title, note]`
    pub blocked: Vec<[String; 5]>,
    /// `[slug, status, priority, title]`
    pub mine: Vec<[String; 4]>,
    /// `[slug, started]`
    pub stale: Vec<[String; 2]>,
    /// More tasks are done than `done_hint` allows.
    pub archive_hint: bool,
}

#[must_use]
pub fn digest(doc: &Document, now: NaiveDateTime, stale_hours: u32, done_hint: u32) -> Digest {
    let mut out = Digest {
        project: frontmatter_value(doc, "project").unwrap_or("").to_owned(),
        ..Digest::default()
    };
    let limit = i64::from(stale_hours) * 60;
    for task in doc.tasks() {
        let (status, owner) = (field(task, "status"), field(task, "owner"));
        let (slug, priority) = (field(task, "slug"), field(task, "priority"));
        let title = block(task, &BlockKind::Title);
        out.total += 1;
        if let Some(at) = STATUSES.iter().position(|s| *s == status) {
            out.counts[at] += 1;
        }
        match owner {
            "me" => out.me += 1,
            "agent" => out.agent += 1,
            _ => {}
        }
        let own = |s: &str| s.to_owned();
        if status == "review" {
            out.review.push([
                own(slug),
                own(owner),
                own(priority),
                own(title),
                task.block(&BlockKind::Trace)
                    .map(|b| trace_summary(&b.value))
                    .unwrap_or_default(),
            ]);
        }
        if status == "blocked" {
            out.blocked.push([
                own(slug),
                own(owner),
                own(priority),
                own(title),
                own(block(task, &BlockKind::Note)),
            ]);
        }
        if owner == "me" && (status == "backlog" || status == "in-progress") {
            out.mine
                .push([own(slug), own(status), own(priority), own(title)]);
        }
        if status == "in-progress" && owner == "agent" {
            let started = task
                .block(&BlockKind::Run)
                .and_then(|run| started_stamp(&run.value));
            match started {
                Some((text, at)) if (now - at).num_minutes() > limit => {
                    out.stale.push([own(slug), text]);
                }
                Some(_) => {}
                None => out.stale.push([own(slug), "no-run".to_owned()]),
            }
        }
    }
    out.archive_hint = out.counts[3] > usize::try_from(done_hint).unwrap_or(usize::MAX);
    out
}

/// # Errors
/// [`MedhaError::Usage`] when the file cannot be read.
pub fn run(cli: &Cli, args: &IndexArgs, clock: &dyn Clock) -> Result<VerbOutput, MedhaError> {
    let doc = Document::read_file(&args.file)?;
    let data = digest(&doc, clock.now(), args.stale_hours, args.done_hint);
    let done = data.counts[3];
    let archive_hint = data.archive_hint;

    if cli.json {
        let count_map: serde_json::Map<String, serde_json::Value> = STATUSES
            .iter()
            .zip(data.counts)
            .map(|(name, n)| ((*name).to_owned(), json!(n)))
            .collect();
        let value = json!({
            "archive_hint": archive_hint,
            "blocked": data.blocked.iter().map(|r| json!({
                "slug": r[0], "owner": r[1], "priority": r[2], "title": r[3], "note": r[4],
            })).collect::<Vec<_>>(),
            "counts": count_map,
            "done_count": done,
            "mine": data.mine.iter().map(|r| json!({
                "slug": r[0], "status": r[1], "priority": r[2], "title": r[3],
            })).collect::<Vec<_>>(),
            "owner_counts": {"agent": data.agent, "me": data.me},
            "project": data.project,
            "review": data.review.iter().map(|r| json!({
                "slug": r[0], "owner": r[1], "priority": r[2], "title": r[3], "trace": r[4],
            })).collect::<Vec<_>>(),
            "stale": data.stale.iter().map(|r| json!({"slug": r[0], "started": r[1]})).collect::<Vec<_>>(),
            "total": data.total,
        });
        return Ok(VerbOutput::new(json_pretty(&value), String::new()));
    }

    let mut out = String::new();
    out.push_str(&format!("project={}\ntotal={}\n", data.project, data.total));
    for (name, n) in STATUSES.iter().zip(data.counts) {
        out.push_str(&format!("counts {name}={n}\n"));
    }
    out.push_str(&format!(
        "owner_counts me={}\nowner_counts agent={}\n",
        data.me, data.agent
    ));
    for row in &data.review {
        out.push_str(&format!(
            "review={}\t{}\t{}\t{}\ttrace={}\n",
            row[0], row[1], row[2], row[3], row[4]
        ));
    }
    for row in &data.blocked {
        out.push_str(&format!(
            "blocked={}\t{}\t{}\t{}\t{}\n",
            row[0], row[1], row[2], row[3], row[4]
        ));
    }
    for row in &data.mine {
        out.push_str(&format!(
            "mine={}\t{}\t{}\t{}\n",
            row[0], row[1], row[2], row[3]
        ));
    }
    for row in &data.stale {
        out.push_str(&format!("stale={}\t{}\n", row[0], row[1]));
    }
    out.push_str(&format!("done_count={done}\n"));
    if archive_hint {
        out.push_str("archive_hint=yes\n");
    }
    Ok(VerbOutput::new(out, String::new()))
}

#[cfg(test)]
mod tests {
    use super::trace_summary;

    #[test]
    fn trace_prefers_the_link_text() {
        assert_eq!(
            trace_summary("[odd/tasks/a.md](\\\\wsl\\a.md) · commits a1b"),
            "odd/tasks/a.md"
        );
        assert_eq!(
            trace_summary("commits 5776c7b · diffstat 3 files changed"),
            "commits 5776c7b"
        );
        assert_eq!(trace_summary("plain"), "plain");
        assert_eq!(trace_summary("[not a link] · x"), "[not a link]");
    }
}
