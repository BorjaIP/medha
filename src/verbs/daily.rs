//! `medha daily`: what needs the person today, across every active project.
//!
//! Read-only. It reads each `medha/*/project.md` (never `logs/`), digests the active
//! ones with the same function `medha index` uses and prints three buckets per
//! project: review, mine, blocked. No lock, nothing written.

use std::ffi::OsString;

use serde_json::json;

use crate::cli::{Cli, DailyArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::verbs::index::{Digest, digest};
use crate::verbs::{
    VerbOutput, frontmatter_value, json_pretty, project_entries, read_snapshot, slug_in_vault,
};

struct Entry {
    project: String,
    title: String,
    digest: Digest,
}

/// # Errors
/// [`MedhaError::Usage`] for a missing config, an unlisted vault or a symlink
/// escape; the codec's error for a ledger that is not UTF-8 text.
pub fn run(
    cli: &Cli,
    args: &DailyArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let now = clock.now();
    let mut active: Vec<Entry> = Vec::new();
    for (folder, file) in project_entries(&vault)? {
        let doc = Document::from_bytes(&read_snapshot(&file)?)?;
        if frontmatter_value(&doc, "status") != Some("active") {
            continue;
        }
        let project = slug_in_vault(&doc, &folder);
        let title = frontmatter_value(&doc, "title")
            .filter(|title| !title.is_empty())
            .map_or_else(|| project.clone(), str::to_owned);
        let mut data = digest(&doc, now, args.stale_hours, args.done_hint);
        // `priority::high` first, otherwise the order of the file.
        data.mine.sort_by_key(|row| row[2] != "high");
        active.push(Entry {
            project,
            title,
            digest: data,
        });
    }

    let count = |pick: fn(&Digest) -> usize| active.iter().map(|e| pick(&e.digest)).sum::<usize>();
    let review = count(|d| d.review.len());
    let mine = count(|d| d.mine.len());
    let blocked = count(|d| d.blocked.len());
    let attention = review + mine + blocked;
    let date = now.format("%Y-%m-%d").to_string();

    if cli.json {
        let mut value = json!({
            "active_projects": active.iter().map(|e| e.project.clone()).collect::<Vec<_>>(),
            "archive_hints": [],
            "blocked": [],
            "date": date,
            "mine": [],
            "review": [],
            "totals": {"attention": attention, "blocked": blocked, "mine": mine, "review": review},
            "vault": vault.display().to_string(),
        });
        let (mut hints, mut blocked_rows, mut mine_rows, mut review_rows) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for entry in &active {
            let project = &entry.project;
            if entry.digest.archive_hint {
                hints.push(json!({
                    "done": entry.digest.counts[3],
                    "project": project,
                    "threshold": args.done_hint,
                }));
            }
            for r in &entry.digest.review {
                review_rows.push(json!({
                    "owner": r[1], "priority": r[2], "project": project,
                    "slug": r[0], "title": r[3], "trace": r[4],
                }));
            }
            for r in &entry.digest.mine {
                mine_rows.push(json!({
                    "owner": "me", "priority": r[2], "project": project,
                    "slug": r[0], "status": r[1], "title": r[3],
                }));
            }
            for r in &entry.digest.blocked {
                blocked_rows.push(json!({
                    "note": r[4], "owner": r[1], "priority": r[2], "project": project,
                    "slug": r[0], "title": r[3],
                }));
            }
        }
        if let Some(map) = value.as_object_mut() {
            map.insert("archive_hints".to_owned(), json!(hints));
            map.insert("blocked".to_owned(), json!(blocked_rows));
            map.insert("mine".to_owned(), json!(mine_rows));
            map.insert("review".to_owned(), json!(review_rows));
        }
        return Ok(VerbOutput::new(json_pretty(&value), String::new()));
    }

    if attention == 0 {
        return Ok(VerbOutput::new(
            "All clear: nothing needs your attention.\n".to_owned(),
            String::new(),
        ));
    }
    let mut out = format!("Medha Daily - {date}\n{}\n", "-".repeat(44));
    for entry in &active {
        let d = &entry.digest;
        if d.review.is_empty() && d.mine.is_empty() && d.blocked.is_empty() {
            continue;
        }
        out.push_str(&format!("{} ({})\n", entry.title, entry.project));
        for r in &d.review {
            let trace = if r[4].is_empty() { "-" } else { r[4].as_str() };
            out.push_str(&format!(
                "  [review]  {} ({}): {} -> {trace}\n",
                r[0], r[2], r[3]
            ));
        }
        for r in &d.mine {
            out.push_str(&format!("  [mine]    {} ({}): {}\n", r[0], r[2], r[3]));
        }
        for r in &d.blocked {
            let note = if r[4].is_empty() {
                "no note"
            } else {
                r[4].as_str()
            };
            out.push_str(&format!(
                "  [blocked] {} ({}): {} ({note})\n",
                r[0], r[2], r[3]
            ));
        }
        out.push('\n');
    }
    out.push_str(&format!(
        "{}\n{attention} need your attention",
        "-".repeat(44)
    ));
    for (n, label) in [(review, "in review"), (mine, "mine"), (blocked, "blocked")] {
        if n > 0 {
            out.push_str(&format!(" · {n} {label}"));
        }
    }
    out.push('\n');
    Ok(VerbOutput::new(out, String::new()))
}
