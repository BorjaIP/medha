use std::path::Path;

use chrono::NaiveDateTime;

use crate::error::MedhaError;
use crate::verbs::done::hexes_of;
use crate::verbs::{VerbOutput, dir_of};

use super::evidence::classify;
use super::list::{age_secs, age_text};
use super::loading::{load, review_rows};
use super::model::{Ctx, DIGEST_LIMIT, Project, Row, STALE_SECS, silent};
use super::prs::Prs;

pub(super) fn loop_stop(dir: &Path) -> Option<(String, String)> {
    let rounds = std::fs::read_to_string(crate::paths::state_file(dir, "loop-log.md")).ok()?;
    let ledger = std::fs::read_to_string(dir.join("loop.md")).ok()?;
    let started = rounds
        .lines()
        .filter(|line| line.starts_with("**Round:** "))
        .filter_map(|line| {
            line.trim_end_matches('\r')
                .split(" · ")
                .nth(1)?
                .strip_prefix("started ")
        })
        .next_back()
        .filter(|date| !date.is_empty())?;
    let last = ledger
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .rfind(|line| line.starts_with("**Stop:** "))?;
    let mut fields = last.split(" · ");
    let condition = fields.next()?.get(10..).filter(|c| !c.is_empty())?;
    let date = fields.next().unwrap_or("");
    let detail = fields.next().unwrap_or("");
    (date >= started).then(|| (condition.to_owned(), detail.to_owned()))
}

pub(super) struct DigestRow {
    pub(super) group: u8,
    pub(super) age: Option<i64>,
    pub(super) project: String,
    pub(super) slug: String,
    pub(super) text: String,
}

pub(super) fn digest_row(
    project: &Project,
    row: &Row,
    now: NaiveDateTime,
    prs: &mut Prs,
) -> DigestRow {
    let class = classify(project.repo.as_deref(), row, prs);
    let age = age_secs(now, &row.when);
    let (group, label) = match row.outcome {
        Some(outcome @ ("failed" | "budget-stop" | "aborted")) => (1, outcome.to_owned()),
        _ if class.name == Some("merged") => (2, "merged".to_owned()),
        _ if class.stale || age.is_some_and(|secs| secs > STALE_SECS) => (1, "[stale]".to_owned()),
        _ => (
            3,
            class
                .name
                .or(row.outcome)
                .unwrap_or("no verdict")
                .to_owned(),
        ),
    };
    let reference = if !class.proof.is_empty() {
        class.proof.clone()
    } else if !row.sha.is_empty() {
        format!("sha {}", row.sha)
    } else {
        hexes_of(&row.trace)
            .first()
            .map(|hex| format!("sha {hex}"))
            .unwrap_or_default()
    };
    let mut detail = if group == 3 && !row.diff.is_empty() {
        format!("diff {}", row.diff)
    } else {
        reference
    };
    if let Some(reason) = row.baseline.strip_prefix("waived · ") {
        let reason = reason.rsplit_once(" · ").map_or(reason, |(head, _)| head);
        if !detail.is_empty() {
            detail.push_str(" · ");
        }
        detail.push_str(&format!("waived: {reason}"));
    }
    let mut text = format!("{} · {label}", age_text(age));
    if !detail.is_empty() {
        text.push_str(&format!(" · {detail}"));
    }
    DigestRow {
        group,
        age,
        project: project.name.clone(),
        slug: row.slug.clone(),
        text,
    }
}

pub(super) fn digest(ctx: &Ctx, only: Option<&str>) -> Result<VerbOutput, MedhaError> {
    let now = ctx.clock.now();
    let mut rows = Vec::new();
    let mut counts: Vec<(usize, String)> = Vec::new();
    let mut stops = Vec::new();
    let mut prs = Prs::default();
    for project in load(&ctx.vault, only, ctx.env)? {
        if let Some((condition, detail)) = loop_stop(&dir_of(&project.file)) {
            let rank = match condition.as_str() {
                "stall" => 1,
                c if c.starts_with("budget-") => 2,
                _ => 3,
            };
            stops.push((rank, project.name.clone(), condition, detail));
        }
        let waiting = review_rows(&project.doc);
        if !waiting.is_empty() {
            counts.push((waiting.len(), project.name.clone()));
        }
        rows.extend(
            waiting
                .iter()
                .map(|row| digest_row(&project, row, now, &mut prs)),
        );
    }
    if rows.is_empty() && stops.is_empty() {
        return Ok(silent(1));
    }
    let mut out = String::new();
    if !counts.is_empty() {
        counts.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let line: Vec<String> = counts
            .iter()
            .map(|(n, name)| format!("{name}: {n}"))
            .collect();
        out.push_str(&format!("{}\n", line.join(" · ")));
    }
    rows.sort_by(|a, b| {
        a.group
            .cmp(&b.group)
            .then_with(|| b.age.unwrap_or(-1).cmp(&a.age.unwrap_or(-1)))
            .then_with(|| a.project.cmp(&b.project))
            .then_with(|| a.slug.cmp(&b.slug))
    });
    let mut last = 0;
    for row in rows.iter().take(DIGEST_LIMIT) {
        if row.group != last {
            out.push_str(match row.group {
                1 => "1) failed/stale\n",
                2 => "2) already on main\n",
                _ => "3) needs eyes\n",
            });
            last = row.group;
        }
        out.push_str(&format!("   - {} · {}\n", row.slug, row.text));
    }
    if rows.len() > DIGEST_LIMIT {
        out.push_str(&format!("+{} more\n", rows.len() - DIGEST_LIMIT));
    }
    stops.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let mut last = 0;
    for (rank, project, condition, detail) in &stops {
        if *rank != last {
            out.push_str(match rank {
                1 => "stalled rounds\n",
                2 => "rounds out of budget\n",
                _ => "rounds stopped\n",
            });
            last = *rank;
        }
        let detail = if condition == "stall" {
            format!("{detail} · 2 rounds without shrinking")
        } else {
            detail.clone()
        };
        out.push_str(&format!("   - {project} · stop {condition} · {detail}\n"));
    }
    Ok(VerbOutput::new(out, String::new()))
}
