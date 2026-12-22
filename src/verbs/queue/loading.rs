use std::ffi::OsString;
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveTime};

use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::done::sha_of;
use crate::verbs::{
    block_of, frontmatter_value, outcome_in, project_entries, read_snapshot, resolve_repo_dir,
};

use super::model::{Project, Row};
use super::prs::{prs_of, push_pr};

pub(super) fn load(
    vault: &Path,
    only: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Vec<Project>, MedhaError> {
    let mut projects = Vec::new();
    for (name, file) in project_entries(vault)? {
        if only.is_some_and(|only| only != name) {
            continue;
        }
        let doc = Document::from_bytes(&read_snapshot(&file)?)?;
        let repo = repo_of(&file, &doc, env);
        projects.push(Project {
            name,
            file,
            doc,
            repo,
        });
    }
    Ok(projects)
}

pub(super) fn repo_of(
    file: &Path,
    doc: &Document,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    frontmatter_value(doc, "repo").and_then(|raw| resolve_repo_dir(file, raw, env))
}

pub(super) fn verified_stamp(run: &str) -> Option<String> {
    run.match_indices("verified").find_map(|(at, word)| {
        let rest = &run[at + word.len()..];
        if !rest.starts_with([' ', '\t']) {
            return None;
        }
        let mut tokens = rest.split_whitespace();
        let date = tokens
            .next()
            .filter(|t| t.bytes().all(|b| b.is_ascii_digit() || b == b'-'))?;
        let time: String = tokens
            .next()?
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == ':')
            .collect();
        (!time.is_empty()).then(|| format!("{date} {time}"))
    })
}

pub(super) fn date_prefix(text: &str, need_time: bool) -> Option<String> {
    let date = text
        .get(..10)
        .filter(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok())?;
    let rest = &text[10..];
    let after = rest.trim_start_matches([' ', '\t']);
    let time = after
        .get(..5)
        .filter(|time| NaiveTime::parse_from_str(time, "%H:%M").is_ok());
    match time {
        Some(time) if after.len() < rest.len() => Some(format!("{date} {time}")),
        _ if need_time => None,
        _ => Some(date.to_owned()),
    }
}

pub(super) fn when_of(run: &str) -> Option<String> {
    run.match_indices("ended")
        .find_map(|(at, word)| {
            let rest = &run[at + word.len()..];
            let trimmed = rest.trim_start_matches([' ', '\t']);
            (trimmed.len() < rest.len())
                .then(|| date_prefix(trimmed, true))
                .flatten()
        })
        .or_else(|| {
            (0..run.len())
                .filter(|at| run.is_char_boundary(*at))
                .find_map(|at| date_prefix(&run[at..], false))
        })
}

pub(super) fn row_of(task: &crate::ledger::TaskBlock) -> Option<Row> {
    let mut row = Row {
        slug: task.slug()?.to_owned(),
        title: block_of(task, &BlockKind::Title).to_owned(),
        baseline: block_of(task, &BlockKind::Baseline).to_owned(),
        ..Row::default()
    };
    for run in task.blocks_of(&BlockKind::Run) {
        let run = run.value.as_str();
        row.outcome = outcome_in(run).or(row.outcome);
        for number in prs_of(run) {
            push_pr(&mut row.prs, number);
        }
        if let Some(found) = verified_stamp(run) {
            row.stamp = found;
        }
        if let Some(sha) = sha_of(run) {
            row.sha = sha.to_owned();
        }
        if let Some(diff) = run
            .split([' ', '\t'])
            .find_map(|token| token.strip_prefix("diff:"))
            .filter(|diff| !diff.is_empty())
        {
            row.diff = diff.to_owned();
        }
        if let Some(when) = when_of(run) {
            row.when = when;
        }
    }
    let trace = task.last_block(&BlockKind::Trace);
    row.has_trace = trace.is_some();
    row.trace = trace.map(|block| block.value.clone()).unwrap_or_default();
    for number in prs_of(&row.trace) {
        push_pr(&mut row.prs, number);
    }
    if row.outcome == Some("ci") {
        row.prs = crate::verbs::review::ci::receipt(task)
            .map(prs_of)
            .unwrap_or_default();
        row.sha.clear();
    }
    Some(row)
}

pub(super) fn review_rows(doc: &Document) -> Vec<Row> {
    doc.tasks()
        .iter()
        .filter(|task| task.status() == Some("review"))
        .filter_map(row_of)
        .collect()
}

pub(super) fn in_progress_rows(doc: &Document) -> Vec<Row> {
    doc.tasks()
        .iter()
        .filter(|task| task.status() == Some("in-progress"))
        .filter_map(row_of)
        .collect()
}

pub(super) fn blocked_rows(doc: &Document) -> Vec<Row> {
    doc.tasks()
        .iter()
        .filter(|task| task.status() == Some("blocked"))
        .filter_map(row_of)
        .collect()
}

pub(super) fn open_rows(doc: &Document) -> Vec<Row> {
    review_rows(doc)
        .into_iter()
        .chain(in_progress_rows(doc))
        .chain(blocked_rows(doc))
        .collect()
}

pub(super) fn done_rows(doc: &Document) -> Vec<Row> {
    doc.tasks()
        .iter()
        .filter(|task| task.status() == Some("done"))
        .filter(|task| task.field("owner").is_none_or(|field| field.value != "me"))
        .filter_map(row_of)
        .collect()
}
