use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;

use chrono::NaiveDateTime;
use serde_json::json;

use super::BenchArgs;
use crate::cli::Cli;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::{VerbOutput, dir_of, find_project_in_vault, json_pretty, read_snapshot};

use super::part;

#[derive(Default)]
struct Group {
    n: usize,
    passed: usize,
    hours: Vec<f64>,
    confidence: Vec<i64>,
    diff: Vec<i64>,
    rework: usize,
    tokens: i64,
    cases: BTreeMap<String, (usize, usize)>,
}

fn spent_tokens(budget: &str) -> Option<i64> {
    part(budget, "spent ")?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn case_of(slug: &str, variant: &str) -> String {
    let base = slug.rsplit_once('-').map_or(slug, |(head, _)| head);
    let suffix = format!("-{}", super::clone::kebab(variant));
    base.strip_suffix(suffix.as_str())
        .unwrap_or(base)
        .to_owned()
}

impl Group {
    fn per_success(&self) -> Option<i64> {
        (self.passed > 0 && self.tokens > 0).then(|| self.tokens / self.passed as i64)
    }

    fn consistency(&self) -> String {
        let all = self.cases.values().filter(|(n, p)| p == n).count();
        let none = self.cases.values().filter(|(_, p)| *p == 0).count();
        let mixed = self.cases.len() - all - none;
        format!(
            "{} case(s): {all} passed every run, {none} passed none, {mixed} mixed",
            self.cases.len()
        )
    }
}

fn diff_size(text: &str) -> Option<i64> {
    let (added, rest) = text.split_once('/')?;
    let removed = rest.split(',').next()?;
    let added: i64 = added.trim_start_matches('+').trim().parse().ok()?;
    let removed: i64 = removed.trim_start_matches('-').trim().parse().ok()?;
    Some(added + removed)
}

fn pr_count(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut count = 0;
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'#' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit) {
            count += 1;
            at += 1;
            while at < bytes.len() && bytes[at].is_ascii_digit() {
                at += 1;
            }
        } else {
            at += 1;
        }
    }
    count
}

fn stamp(run: &str, prefix: &str) -> Option<NaiveDateTime> {
    let raw = part(run, prefix)?.trim();
    NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%SZ"))
        .ok()
}

fn median_i(mut values: Vec<i64>) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    let middle = values.len() / 2;
    Some(if values.len().is_multiple_of(2) {
        (values[middle - 1] + values[middle]) / 2
    } else {
        values[middle]
    })
}

fn median_f(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    Some(if values.len().is_multiple_of(2) {
        (values[middle - 1] + values[middle]) / 2.0
    } else {
        values[middle]
    })
}

fn spread(values: &[f64]) -> Option<(f64, f64)> {
    let mut iter = values.iter().copied();
    let first = iter.next()?;
    Some(iter.fold((first, first), |(min, max), value| {
        (min.min(value), max.max(value))
    }))
}

pub(super) fn run(
    cli: &Cli,
    args: &BenchArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let vault = crate::config::resolve_vault(cli.vault.as_deref(), env)?;
    let tag = args
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|tag| !tag.is_empty());
    let mut dirs: Vec<PathBuf> = match args.project.as_deref() {
        Some(project) => vec![dir_of(&find_project_in_vault(&vault, project)?)],
        None => std::fs::read_dir(vault.join("medha"))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .filter(|path| path.is_dir())
                    .collect()
            })
            .unwrap_or_default(),
    };
    dirs.sort();
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let mut skipped = 0usize;
    for dir in dirs {
        let file = dir.join("project.md");
        if !file.is_file() {
            continue;
        }
        let doc = Document::from_bytes(&read_snapshot(&file)?)?;
        for task in doc.tasks() {
            let Some(bench) = task.field("bench") else {
                continue;
            };
            if let Some(want) = tag
                && bench.value.as_str() != want
            {
                continue;
            }
            if task.field("holdout").is_some() != args.holdout {
                continue;
            }
            let run = task
                .last_block(&BlockKind::Run)
                .map(|block| block.value.as_str())
                .unwrap_or_default();
            let Some(outcome) = part(run, "outcome ") else {
                skipped += 1;
                continue;
            };
            let key = match task.field("variant") {
                Some(field) => field.value.clone(),
                None => part(run, "harness ")
                    .map(str::to_owned)
                    .or_else(|| part(run, "harness:").map(str::to_owned))
                    .unwrap_or_else(|| "unknown".to_owned()),
            };
            let case = case_of(task.slug().unwrap_or_default(), &key);
            let key = if args.arms {
                format!("{}/{key}", bench.value)
            } else {
                key
            };
            let group = groups.entry(key).or_default();
            group.n += 1;
            let won = outcome.trim_start().starts_with("passed");
            let seen = group.cases.entry(case).or_default();
            seen.0 += 1;
            if won {
                group.passed += 1;
                seen.1 += 1;
            }
            if let Some(tokens) = task
                .last_block(&BlockKind::Budget)
                .and_then(|block| spent_tokens(&block.value))
            {
                group.tokens += tokens;
            }
            if let (Some(start), Some(end)) = (stamp(run, "started "), stamp(run, "ended ")) {
                group
                    .hours
                    .push(end.signed_duration_since(start).num_minutes() as f64 / 60.0);
            }
            if let Some(value) = part(run, "confidence ").and_then(|c| c.trim().parse().ok()) {
                group.confidence.push(value);
            }
            if let Some(size) = part(run, "diff:").and_then(diff_size) {
                group.diff.push(size);
            }
            if task
                .blocks_of(&BlockKind::Trace)
                .any(|block| pr_count(&block.value) > 1)
            {
                group.rework += 1;
            }
        }
    }
    if groups.is_empty() {
        let suffix = tag.map(|tag| format!(" for tag {tag}")).unwrap_or_default();
        return Ok(VerbOutput::new(
            format!("no bench trials{suffix}\n"),
            String::new(),
        ));
    }
    if cli.json {
        let rows: Vec<_> = groups
            .iter()
            .map(|(variant, group)| {
                json!({
                    "variant": variant,
                    "n": group.n,
                    "median_hours": median_f(group.hours.clone()),
                    "passed": group.passed,
                    "median_confidence": median_i(group.confidence.clone()),
                    "median_diff": median_i(group.diff.clone()),
                    "rework": group.rework,
                    "tokens": group.tokens,
                    "tokens_per_success": group.per_success(),
                    "cases": group.cases.len(),
                })
            })
            .collect();
        return Ok(VerbOutput::new(
            json_pretty(&json!({ "variants": rows, "skipped": skipped })),
            String::new(),
        ));
    }
    let mut out = String::from(
        "variant | n | median hours | % passed | median confidence | median diff | rework\n",
    );
    for (variant, group) in &groups {
        let hours = median_f(group.hours.clone())
            .map_or_else(|| "-".to_owned(), |hours| format!("{hours:.1}"));
        let passed = if group.n == 0 {
            0.0
        } else {
            group.passed as f64 / group.n as f64 * 100.0
        };
        let confidence = median_i(group.confidence.clone())
            .map_or_else(|| "-".to_owned(), |value| value.to_string());
        let diff =
            median_i(group.diff.clone()).map_or_else(|| "-".to_owned(), |value| value.to_string());
        out.push_str(&format!(
            "{variant} | {} | {hours} | {passed:.0}% | {confidence} | {diff} | {}\n",
            group.n, group.rework
        ));
    }
    out.push('\n');
    for (variant, group) in &groups {
        if let Some((min, max)) = spread(&group.hours) {
            out.push_str(&format!("spread {variant}: {min:.1}h-{max:.1}h\n"));
        }
        if let Some(cost) = group.per_success() {
            out.push_str(&format!("cost {variant}: {cost} tokens per success\n"));
        }
        out.push_str(&format!("runs {variant}: {}\n", group.consistency()));
    }
    out.push_str(&format!(
        "{skipped} task(s) skipped for having no receipt\n"
    ));
    Ok(VerbOutput::new(out, String::new()))
}
