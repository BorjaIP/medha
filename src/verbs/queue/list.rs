use std::io::IsTerminal;

use chrono::{NaiveDate, NaiveDateTime};

use crate::clock;
use crate::error::MedhaError;
use crate::verbs::VerbOutput;
use crate::verbs::done::has_origin_main;

use super::evidence::{Remote, classify, closed_of, closed_section};
use super::loading::{done_rows, load, review_rows};
use super::model::{AGING_SECS, Ctx, STALE_SECS};
use super::prs::Prs;

pub(super) fn age_secs(now: NaiveDateTime, when: &str) -> Option<i64> {
    let then = NaiveDateTime::parse_from_str(when, clock::FORMAT)
        .ok()
        .or_else(|| {
            NaiveDate::parse_from_str(when, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
        })?;
    Some((now - then).num_seconds().max(0))
}

pub(super) fn age_text(secs: Option<i64>) -> String {
    secs.map_or_else(
        || "unknown".to_owned(),
        |secs| match secs / 3600 {
            hours if hours >= 24 => format!("{}d", hours / 24),
            hours => format!("{hours}h"),
        },
    )
}

pub(super) fn color_wanted(ctx: &Ctx) -> bool {
    !ctx.cli.no_color
        && (ctx.env)("NO_COLOR").is_none_or(|value| value.is_empty())
        && std::io::stdout().is_terminal()
}

pub(super) struct Entry {
    pub(super) rank: u8,
    pub(super) order: u8,
    pub(super) project: String,
    pub(super) slug: String,
    pub(super) verdict: String,
    pub(super) class: Option<&'static str>,
    pub(super) tags: String,
    pub(super) evidence: String,
}

pub(super) fn list(ctx: &Ctx, only: Option<&str>) -> Result<VerbOutput, MedhaError> {
    let now = ctx.clock.now();
    let mut entries = Vec::new();
    let mut closed = Vec::new();
    let mut prs = Prs::default();
    for project in load(&ctx.vault, only, ctx.env)? {
        for row in review_rows(&project.doc) {
            let class = classify(project.repo.as_deref(), &row, &mut prs);
            let verdict = if class.stale {
                "stale"
            } else {
                row.outcome.unwrap_or("")
            };
            let age = age_secs(now, &row.when);
            let mut tags = String::new();
            if age.is_some_and(|secs| secs > AGING_SECS) {
                tags.push_str(" [aging]");
                if age.is_some_and(|secs| secs > STALE_SECS) && verdict != "stale" {
                    tags.push_str(" [stale]");
                }
            }
            entries.push(Entry {
                rank: match verdict {
                    "failed" | "budget-stop" | "aborted" | "stale" => 0,
                    "" => 1,
                    _ => 2,
                },
                order: match class.name {
                    Some("merged") => 0,
                    Some("reversible") => 1,
                    Some(_) => 2,
                    None => 3,
                },
                project: project.name.clone(),
                evidence: row.evidence(),
                slug: row.slug,
                verdict: verdict.to_owned(),
                class: class.name,
                tags,
            });
        }
        let done = done_rows(&project.doc);
        if !done.is_empty() {
            let remote = match project.repo.as_deref() {
                Some(repo) if has_origin_main(repo) => Remote::Main(repo),
                Some(_) => Remote::NoMain,
                None => Remote::NoRepo,
            };
            closed.extend(
                done.into_iter()
                    .map(|row| closed_of(&project.name, remote, row, &mut prs)),
            );
        }
    }
    let exit_code = if entries.is_empty() { 1 } else { 0 };
    let mut out = String::new();
    if entries.is_empty() {
        out.push_str("nothing to review\n");
    } else {
        entries.sort_by(|a, b| {
            (a.rank, a.order, &a.project, &a.slug).cmp(&(b.rank, b.order, &b.project, &b.slug))
        });
        let (green, red, yellow, off) = if color_wanted(ctx) {
            ("\x1b[32m", "\x1b[31m", "\x1b[33m", "\x1b[0m")
        } else {
            ("", "", "", "")
        };
        for entry in &entries {
            let label = match entry.verdict.as_str() {
                "passed" => format!("{green}passed{off}"),
                "stale" => format!("{red}[stale]{off}"),
                "" => format!("{yellow}no verdict{off}"),
                other => format!("{red}{other}{off}"),
            };
            let class = entry
                .class
                .map_or(String::new(), |class| format!("{class} · "));
            out.push_str(&format!(
                "{class}{:<10} {:<28} {label}{}\n           {}\n",
                entry.project, entry.slug, entry.tags, entry.evidence
            ));
        }
        out.push_str(&format!("\n{} waiting\n", entries.len()));
    }
    closed_section(&mut out, &closed);
    Ok(VerbOutput {
        stdout: out,
        exit_code,
        ..VerbOutput::default()
    })
}
