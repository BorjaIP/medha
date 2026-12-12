use serde_json::json;

use super::model::{Plugin, Report};
use super::{IDLE_DAYS, STATUSES};
use crate::verbs::json_pretty;

pub(super) struct Palette {
    reset: &'static str,
    bold: &'static str,
    dim: &'static str,
    red: &'static str,
    yellow: &'static str,
    green: &'static str,
}

impl Palette {
    pub(super) fn new(on: bool) -> Self {
        if on {
            Self {
                reset: "\x1b[0m",
                bold: "\x1b[1m",
                dim: "\x1b[2m",
                red: "\x1b[31m",
                yellow: "\x1b[33m",
                green: "\x1b[32m",
            }
        } else {
            Self {
                reset: "",
                bold: "",
                dim: "",
                red: "",
                yellow: "",
                green: "",
            }
        }
    }
}

pub(super) fn count_map(counts: [usize; 5]) -> serde_json::Value {
    let map: serde_json::Map<String, serde_json::Value> = STATUSES
        .iter()
        .zip(counts)
        .map(|(name, n)| ((*name).to_owned(), json!(n)))
        .collect();
    serde_json::Value::Object(map)
}

pub(super) fn json_report(report: &Report, ok: bool) -> String {
    let totals = report.totals();
    let plugin_version = match &report.plugin {
        Plugin::Installed(version) => version.clone(),
        _ => None,
    };
    json_pretty(&json!({
        "config": report.config.display().to_string(),
        "counts": count_map(totals),
        "not_a_project": report.not_a_project,
        "ok": ok,
        "plugin_version": plugin_version,
        "problems": report.problems,
        "projects": report.projects.iter().map(|p| json!({
            "counts": count_map(p.counts),
            "project": p.slug,
            "status": p.status,
            "total": p.counts.iter().sum::<usize>(),
        })).collect::<Vec<_>>(),
        "projects_without_notes": report.without_notes,
        "stale_logs": report.stale_logs.iter().map(|log| json!({
            "age_days": log.age_days,
            "empty": log.last_entry.is_none(),
            "last_entry": log.last_entry,
            "path": log.path,
        })).collect::<Vec<_>>(),
        "total": totals.iter().sum::<usize>(),
        "vault": report.vault.as_ref().map(|v| v.display().to_string()),
        "waiting_on_world": report.waiting.iter().map(|w| json!({
            "blockers": w.blockers,
            "project": w.project,
            "slug": w.slug,
            "status": w.status,
        })).collect::<Vec<_>>(),
        "warnings": report.warnings,
    }))
}

pub(super) fn verdict(report: &Report, c: &Palette) -> String {
    let warnings = report.warnings.len();
    if report.problems.is_empty() {
        let extra = if warnings > 0 {
            format!(" ({warnings} warning(s) to review)")
        } else {
            String::new()
        };
        format!("{}ok:{} ledger coherent{extra}\n", c.green, c.reset)
    } else {
        let extra = if warnings > 0 {
            format!(", {warnings} warning(s)")
        } else {
            String::new()
        };
        format!(
            "{}{} problem(s) found{}{extra}\n",
            c.red,
            report.problems.len(),
            c.reset
        )
    }
}

pub(super) fn text_report(report: &Report, c: &Palette) -> String {
    let mut out = format!("{}medha status{}\n", c.bold, c.reset);
    let Some(vault) = &report.vault else {
        out.push('\n');
        out.push_str(&verdict(report, c));
        return out;
    };
    out.push_str(&format!("  vault  {}\n", vault.display()));
    out.push_str(&format!("  config {}\n", report.config.display()));

    let width = report
        .projects
        .iter()
        .map(|p| p.slug.chars().count())
        .max()
        .unwrap_or(0)
        .clamp(4, 24);
    out.push('\n');
    if report.projects.is_empty() {
        for warning in &report.warnings {
            out.push_str(&format!("{}warning:{} {warning}\n", c.yellow, c.reset));
        }
    } else {
        out.push_str(&format!(
            "{}Projects ({}){}\n",
            c.bold,
            report.projects.len(),
            c.reset
        ));
        for p in &report.projects {
            let tint = if p.status == "active" { c.green } else { c.dim };
            out.push_str(&format!(
                "  {:<width$}  {tint}{:<8}{}  backlog {} · in-progress {} · review {} · done {} · blocked {}\n",
                p.slug, p.status, c.reset, p.counts[0], p.counts[1], p.counts[2], p.counts[3], p.counts[4],
            ));
        }
        for warning in &report.warnings {
            out.push_str(&format!("{}warning:{} {warning}\n", c.yellow, c.reset));
        }
    }

    let totals = report.totals();
    out.push_str(&format!("\n{}Tasks{}\n", c.bold, c.reset));
    out.push_str(&format!("  backlog     {}\n", totals[0]));
    out.push_str(&format!("  in-progress {}\n", totals[1]));
    out.push_str(&format!("  review      {}\n", totals[2]));
    out.push_str(&format!("  done        {}\n", totals[3]));
    out.push_str(&format!("  blocked     {}\n", totals[4]));
    out.push_str(&format!(
        "  {}total       {}{}\n",
        c.bold,
        totals.iter().sum::<usize>(),
        c.reset
    ));

    out.push_str(&format!(
        "\n{}Logs with no entry for more than {IDLE_DAYS} days{}\n",
        c.bold, c.reset
    ));
    if report.stale_logs.is_empty() {
        out.push_str(&format!("  {}none{}\n", c.green, c.reset));
    }
    for log in &report.stale_logs {
        match (&log.last_entry, log.age_days) {
            (Some(date), Some(age)) => {
                out.push_str(&format!("  {}  last entry {date} ({age} days)\n", log.path));
            }
            _ => out.push_str(&format!(
                "  {}  no dated entries{}(empty log){}\n",
                log.path, c.dim, c.reset
            )),
        }
    }

    out.push_str(&format!("\n{}Projects without notes/{}\n", c.bold, c.reset));
    if report.without_notes.is_empty() {
        out.push_str(&format!("  {}none{}\n", c.green, c.reset));
    }
    for slug in &report.without_notes {
        out.push_str(&format!(
            "  {slug:<width$}  {}no notes/ folder{}\n",
            c.dim, c.reset
        ));
    }

    out.push_str(&format!("\n{}Obsidian plugin{}\n", c.bold, c.reset));
    match &report.plugin {
        Plugin::NotInstalled => out.push_str("  not installed\n"),
        Plugin::Installed(Some(version)) => out.push_str(&format!("  version {version}\n")),
        Plugin::Installed(None) => out.push_str(&format!(
            "  version {}unknown (no \"version\" key){}\n",
            c.yellow, c.reset
        )),
        Plugin::Broken => {}
    }

    if !report.not_a_project.is_empty() || !report.waiting.is_empty() {
        out.push('\n');
    }
    if !report.not_a_project.is_empty() {
        out.push_str(&format!(
            "not a project: {}\n",
            report.not_a_project.join(", ")
        ));
    }
    for w in &report.waiting {
        out.push_str(&format!(
            "waiting on the world: {} holds {}/{} at {}\n",
            w.blockers.join(", "),
            w.project,
            w.slug,
            w.status
        ));
    }

    out.push('\n');
    out.push_str(&verdict(report, c));
    out
}
