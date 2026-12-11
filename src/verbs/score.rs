//! `medha score --by harness`: what each harness actually produced.
//!
//! Read from the receipts, not from a database: the `**Run:**` line names the harness, the
//! `status::` field says where the task ended, and the two timestamps give the latency.

use std::collections::BTreeMap;
use std::ffi::OsString;

use chrono::NaiveDateTime;
use serde_json::json;

use crate::cli::{Cli, ScoreArgs};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::{VerbOutput, find_project_in_vault, json_pretty, read_snapshot};

#[derive(Default, Clone)]
struct Row {
    runs: u64,
    done: u64,
    review: u64,
    blocked: u64,
    latency: Vec<i64>,
}

/// One row per harness, sorted by name.
fn tally(doc: &Document) -> BTreeMap<String, Row> {
    let mut rows: BTreeMap<String, Row> = BTreeMap::new();
    for task in doc.tasks() {
        let mut harness = "unknown".to_owned();
        let mut latency = None;
        for block in task.blocks_of(&BlockKind::Run) {
            let value = block.value.as_str();
            if let Some(named) = value
                .split([' ', '\t', '·'])
                .find_map(|token| token.strip_prefix("harness:"))
            {
                harness = named.trim().to_owned();
            }
            let started = after(value, "started ");
            let ended = after(value, "ended ");
            if let (Some(start), Some(end)) = (started, ended)
                && let (Ok(start), Ok(end)) = (
                    NaiveDateTime::parse_from_str(&start, "%Y-%m-%d %H:%M"),
                    NaiveDateTime::parse_from_str(&end, "%Y-%m-%d %H:%M"),
                )
            {
                latency = Some(end.signed_duration_since(start).num_seconds());
            }
        }
        let row = rows.entry(harness).or_default();
        row.runs += 1;
        match task.status() {
            Some("done") => row.done += 1,
            Some("review") => row.review += 1,
            Some("blocked") => row.blocked += 1,
            _ => {}
        }
        if let Some(secs) = latency {
            row.latency.push(secs);
        }
    }
    rows
}

/// The timestamp after `word`, up to `:` or a separator: `2026-12-10 09:12`.
fn after(value: &str, word: &str) -> Option<String> {
    let start = value.find(word)? + word.len();
    let rest = &value[start..];
    let end = rest.find(" · ").unwrap_or(rest.len());
    let stamp = rest[..end].trim();
    let stamp = stamp
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    (stamp.len() >= 16).then_some(stamp)
}

fn median(mut values: Vec<i64>) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

pub fn run(
    cli: &Cli,
    args: &ScoreArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    if let Some(field) = args.by.as_deref()
        && field != "harness"
    {
        return Err(MedhaError::Usage(format!(
            "usage: medha score <project> [--by harness] (not {field})"
        )));
    }
    let vault = crate::config::resolve_vault(cli.vault.as_deref(), env)?;
    let file = find_project_in_vault(&vault, &args.project)?;
    let doc = Document::from_bytes(&read_snapshot(&file)?)?;
    let rows = tally(&doc);
    if cli.json {
        let body: Vec<_> = rows
            .iter()
            .map(|(harness, row)| {
                json!({
                    "harness": harness,
                    "runs": row.runs,
                    "done": row.done,
                    "review": row.review,
                    "blocked": row.blocked,
                    "pass_rate": if row.runs == 0 { 0.0 } else { row.done as f64 / row.runs as f64 },
                    "median_latency_s": median(row.latency.clone()),
                })
            })
            .collect();
        return Ok(VerbOutput::new(json_pretty(&json!(body)), String::new()));
    }
    let mut out = String::from("harness        runs  done  review  blocked  pass  median\n");
    for (harness, row) in &rows {
        let pass = if row.runs == 0 {
            0.0
        } else {
            row.done as f64 / row.runs as f64 * 100.0
        };
        let latency = median(row.latency.clone()).map_or_else(
            || "-".to_owned(),
            |secs| {
                if secs >= 3600 {
                    format!("{}h", secs / 3600)
                } else {
                    format!("{}m", secs / 60)
                }
            },
        );
        out.push_str(&format!(
            "{harness:<14} {:>4}  {:>4}  {:>6}  {:>7}  {pass:>3.0}%  {latency}\n",
            row.runs, row.done, row.review, row.blocked
        ));
    }
    Ok(VerbOutput::new(out, String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_line_gives_its_harness_and_its_two_stamps() {
        let run = "started 2026-12-10 09:12 · ended 2026-12-10 10:02 · harness:codex";
        assert_eq!(after(run, "started ").as_deref(), Some("2026-12-10 09:12"));
        assert_eq!(after(run, "ended ").as_deref(), Some("2026-12-10 10:02"));
        assert_eq!(
            run.split([' ', '\t', '·'])
                .find_map(|token| token.strip_prefix("harness:")),
            Some("codex")
        );
    }
}
