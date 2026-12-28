use std::path::Path;

use crate::cli::NoteArgs;
use crate::ledger::{BlockKind, Document, LogEntry};
use crate::verbs::exec::Spend;
use crate::verbs::{add, block_of, collapse, field_of, is_kebab_slug, log, note};
use crate::{lock, worktree};

use super::{Cli, Clock, Ctx, MedhaError, VerbOutput, Verdict, dir_of, month_of, stamp};

pub(super) fn spend(entries: &[Spend]) -> String {
    let total = |field: fn(&Spend) -> Option<u64>| {
        entries
            .iter()
            .map(field)
            .map(|value| value.map(u128::from))
            .sum::<Option<u128>>()
            .map_or_else(|| "unknown".to_owned(), |sum| sum.to_string())
    };
    let tokens = total(|s| s.tokens);
    let calls = total(|s| s.calls);
    let seconds: u128 = entries.iter().map(|s| s.seconds).sum();
    format!("{tokens} tokens, {seconds}s wall, {calls} calls")
}

fn capped(dir: &Path, id: &str, start: &str, end: &str) -> Result<usize, MedhaError> {
    let mut count = 0;
    let suffix = format!(" in run {id}");
    let mut months = vec![month_of(start), month_of(end)];
    months.dedup();
    for month in months {
        let path = dir.join("logs").join(format!("{month}.md"));
        let (_, events) = log::load_log(&path, month)?;
        for entry in events.log_entries() {
            if let LogEntry::Event(event) = entry
                && event.event == "discovered-capped"
                && event
                    .text
                    .as_ref()
                    .is_some_and(|text| text.ends_with(&suffix))
            {
                count += 1;
            }
        }
    }
    Ok(count)
}

fn cell(value: &str) -> String {
    collapse(value).replace('|', "\\|")
}

fn attempts(doc: &Document, rows: &[(String, Verdict)]) -> (String, String) {
    let mut table = String::from(
        "| Task | Outcome | Reason | Branch | PR | Baseline |\n|---|---|---|---|---|---|\n",
    );
    let mut needs = String::new();
    for (slug, verdict) in rows {
        let (outcome, reason) = match verdict {
            Verdict::Review(trace) => ("review", trace.as_str()),
            Verdict::Blocked(why) => ("blocked", why.as_str()),
            Verdict::Skipped(why) => ("skipped", why.trim_start_matches("skipped: ")),
            Verdict::Interrupted(state) if state.starts_with("blocked:") => {
                ("blocked", "interrupted")
            }
            Verdict::Interrupted(state) if state.starts_with("not started") => {
                ("skipped", state.as_str())
            }
            Verdict::Stuck(state) | Verdict::Interrupted(state) => ("in-progress", state.as_str()),
            Verdict::Paused(_) => ("in-progress", "quota"),
            Verdict::NoSlot => continue,
        };
        let reason = cell(reason);
        let pr = reason
            .split_once("PR ")
            .and_then(|(_, trace)| trace.split_whitespace().next())
            .filter(|word| word.starts_with("https://") || word.starts_with("http://"))
            .unwrap_or("-");
        let (branch, baseline) = if outcome == "skipped" {
            ("-".to_owned(), "-")
        } else {
            let status = doc
                .find_task(slug)
                .ok()
                .flatten()
                .and_then(|task| {
                    block_of(task, &BlockKind::Baseline)
                        .split_whitespace()
                        .next()
                })
                .unwrap_or("unknown");
            (worktree::branch_name(slug), status)
        };
        let slug = cell(slug);
        table.push_str(&format!(
            "| {slug} | {outcome} | {reason} | {branch} | {pr} | {baseline} |\n"
        ));
        match outcome {
            "review" => needs.push_str(&format!("- Review {slug}: {reason}\n")),
            "blocked" => needs.push_str(&format!("- {slug}: {reason}. Fix the cause and retry.\n")),
            "in-progress" => needs.push_str(&format!(
                "- {slug}: {reason}. Inspect the worktree before resuming.\n"
            )),
            _ => {}
        }
    }
    (table, needs)
}

fn prior_spend(budget: &str) -> Option<Spend> {
    let (_, usage) = budget.rsplit_once(" · spent ")?;
    let (tokens, rest) = usage.split_once(" tokens, ")?;
    let (calls, rest) = rest.split_once(" calls")?;
    let (_, wall) = rest.rsplit_once(", ")?;
    Some(Spend {
        tokens: tokens.parse().ok(),
        calls: calls.parse().ok(),
        seconds: wall.strip_suffix('s')?.parse().ok()?,
        quota: false,
        reason: None,
        cents: None,
    })
}

fn history(ctx: &Ctx, doc: &Document) -> (Vec<(String, Verdict)>, Vec<Spend>) {
    let mut rows = Vec::new();
    let mut usage: Vec<_> = ctx.journal.spend.iter().map(|(_, s)| s.clone()).collect();
    for (slug, phase, _) in &ctx.journal.workers {
        let task = doc.find_task(slug).ok().flatten();
        let value = |kind| task.map_or("", |t| block_of(t, &kind));
        let verdict = match phase.as_str() {
            "reviewed" => Verdict::Review(value(BlockKind::Trace).to_owned()),
            "blocked" => Verdict::Blocked(
                value(BlockKind::Note)
                    .rsplit_once("blocked: ")
                    .map_or("blocked", |(_, reason)| reason)
                    .to_owned(),
            ),
            _ => continue,
        };
        rows.push((slug.clone(), verdict));
        if ctx.journal.launches(slug) > 0
            && !ctx.journal.spend.iter().any(|(s, _)| s == slug)
            && let Some(entry) = prior_spend(value(BlockKind::Budget))
        {
            usage.push(entry);
        }
    }
    (rows, usage)
}

pub(super) fn topic(id: &str) -> String {
    if is_kebab_slug(id) && id.len() < 240 {
        format!("run-{id}")
    } else {
        format!("run-{}", lock::sha256_hex_32(id.as_bytes()))
    }
}

fn write(
    ctx: &Ctx,
    file: &Path,
    start: &str,
    rows: &[(String, Verdict)],
    stop: &str,
) -> Result<VerbOutput, MedhaError> {
    let end = stamp(ctx.clock);
    let id = collapse(ctx.run_id);
    let program = match ctx.command.as_slice() {
        [line] if ctx.args.harness.is_none() => line.split_whitespace().next(),
        [program, ..] => Some(program.as_str()),
        [] => None,
    }
    .filter(|word| {
        word.chars()
            .all(|c| c.is_alphanumeric() || "-_./ ".contains(c))
    })
    .and_then(|word| Path::new(word).file_name())
    .and_then(|name| name.to_str())
    .unwrap_or("shell");
    let doc = Document::read_file(file)?;
    let (mut combined, mut entries) = history(ctx, &doc);
    combined.extend_from_slice(rows);
    entries.extend_from_slice(&ctx.spend);
    let (table, needs) = attempts(&doc, &combined);
    let usage = spend(&entries);
    let count = capped(&dir_of(file), &id, start, &end)?;
    let mut body = format!(
        "Run ID: {id}\n\nStart: {start}\n\nEnd: {end}\n\n{stop}\n\nCommand: {program}\n\n## Attempts\n\n{table}\nSpend: {usage}\n\n## Discovered\n\ndiscovered-capped: {count}\n\n"
    );
    for task in doc.tasks() {
        for origin in task.blocks_of(&BlockKind::Origin) {
            if let Some((source, run)) = add::origin_parts(&origin.value)
                && run == id
            {
                let slug = field_of(task, "slug");
                let title = collapse(block_of(task, &BlockKind::Title));
                body.push_str(&format!("- {slug}: {title} (source: {source})\n"));
            }
        }
    }
    let labels = ctx.quota.labels(ctx);
    if !labels.is_empty() {
        body.push_str(&format!("\n## Drivers\n\n{labels}"));
    }
    body.push_str(&ctx.quota.digest(stop));
    if let Some(goal) = &ctx.goal {
        body.push_str(&goal.digest());
    }
    body.push_str(&format!("\n## Needs you\n\n{needs}"));
    save(ctx.cli, &ctx.args.project, ctx.clock, ctx.env, &id, body)
}

pub(super) fn save(
    cli: &Cli,
    project: &str,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    id: &str,
    body: String,
) -> Result<VerbOutput, MedhaError> {
    let args = NoteArgs {
        project: project.to_owned(),
        topic: topic(id),
        title: Some("Run digest".to_owned()),
        body: Some(body),
        body_file: None,
        stdin: false,
        heading: None,
        link_task: None,
        append: false,
    };
    note::write(cli, &args, clock, env, true)
}

pub(super) fn finish(
    ctx: &Ctx,
    file: &Path,
    start: &str,
    rows: &[(String, Verdict)],
    out: &mut VerbOutput,
) {
    out.stdout.insert_str(0, &ctx.quota.labels(ctx));
    if ctx.args.no_digest {
        return;
    }
    let stop = out.stdout.lines().next_back().unwrap_or_default();
    match write(ctx, file, start, rows, stop) {
        Ok(note) => {
            out.stdout.push_str(&note.stdout);
            out.stderr.push_str(&note.stderr);
        }
        Err(err) => out
            .stderr
            .push_str(&format!("medha: warning: cannot write run digest: {err}\n")),
    }
}
