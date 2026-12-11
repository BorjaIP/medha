//! `medha status`: a read-only health report for the configured vault.
//!
//! A folder is a project only
//! when it holds a `project.md`; a folder with `notes/` or `logs/` and no board
//! is a lost project (a problem), anything else (`sessions/`) is not a project.
//! No lock, and nothing written without `--check`.

use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde_json::json;

use crate::cli::{Cli, StatusArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::verbs::{VerbOutput, json_pretty};

mod check;

/// An open Run older than this is a claim nobody is working on.
pub const STALE_AFTER_HOURS: u32 = 12;

const STATUSES: [&str; 5] = ["backlog", "in-progress", "review", "done", "blocked"];
/// A log whose last entry is older than this many days is idle.
const IDLE_DAYS: i64 = 31;

struct Project {
    slug: String,
    status: String,
    counts: [usize; 5],
}

struct StaleLog {
    path: String,
    last_entry: Option<String>,
    age_days: Option<i64>,
}

struct Waiting {
    project: String,
    slug: String,
    status: String,
    blockers: Vec<String>,
}

enum Plugin {
    NotInstalled,
    Installed(Option<String>),
    Broken,
}

struct Report {
    vault: Option<PathBuf>,
    config: PathBuf,
    projects: Vec<Project>,
    stale_logs: Vec<StaleLog>,
    without_notes: Vec<String>,
    plugin: Plugin,
    not_a_project: Vec<String>,
    waiting: Vec<Waiting>,
    problems: Vec<String>,
    warnings: Vec<String>,
}

impl Report {
    fn new(config: PathBuf) -> Self {
        Self {
            vault: None,
            config,
            projects: Vec::new(),
            stale_logs: Vec::new(),
            without_notes: Vec::new(),
            plugin: Plugin::NotInstalled,
            not_a_project: Vec::new(),
            waiting: Vec::new(),
            problems: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn totals(&self) -> [usize; 5] {
        let mut sum = [0; 5];
        for project in &self.projects {
            for (slot, n) in sum.iter_mut().zip(project.counts) {
                *slot += n;
            }
        }
        sum
    }
}

struct Palette {
    reset: &'static str,
    bold: &'static str,
    dim: &'static str,
    red: &'static str,
    yellow: &'static str,
    green: &'static str,
}

impl Palette {
    fn new(on: bool) -> Self {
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

/// `- YYYY-MM-DD` or `## YYYY-MM-DD` at the start of a line, then a space or the end.
fn dated_entry(line: &str) -> Option<NaiveDate> {
    let rest = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("## "))?;
    let date = rest.get(..10)?;
    let tail = rest.get(10..)?;
    if !(tail.is_empty() || tail.starts_with(char::is_whitespace)) {
        return None;
    }
    let bytes = date.as_bytes();
    let shaped = bytes.iter().enumerate().all(|(i, b)| {
        if i == 4 || i == 7 {
            *b == b'-'
        } else {
            b.is_ascii_digit()
        }
    });
    if shaped {
        NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
    } else {
        None
    }
}

fn scan_idle_logs(vault: &Path, slug: &str, dir: &Path, today: NaiveDate, out: &mut Vec<StaleLog>) {
    let logs = dir.join("logs");
    let Ok(entries) = std::fs::read_dir(&logs) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "md"))
        .collect();
    files.sort();
    for file in files {
        let text = std::fs::read(&file)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        let last = text.lines().filter_map(dated_entry).next_back();
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rel = format!("medha/{slug}/logs/{name}");
        let _ = vault;
        match last {
            None => out.push(StaleLog {
                path: rel,
                last_entry: None,
                age_days: None,
            }),
            Some(date) => {
                let age = (today - date).num_days();
                if age > IDLE_DAYS {
                    out.push(StaleLog {
                        path: rel,
                        last_entry: Some(date.format("%Y-%m-%d").to_string()),
                        age_days: Some(age),
                    });
                }
            }
        }
    }
}

fn scan_project(report: &mut Report, vault: &Path, dir: &Path, slug: &str, today: NaiveDate) {
    let pm = dir.join("project.md");
    let Ok(doc) = Document::read_file(&pm) else {
        report
            .problems
            .push(format!("{slug}: project.md is not a readable file"));
        return;
    };
    let status = doc
        .frontmatter()
        .and_then(|fm| fm.get("status"))
        .map(|field| field.value.as_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("-")
        .to_owned();
    let mut counts = [0; 5];
    let mut other = 0;
    for task in doc.tasks() {
        let task_status = task.status().unwrap_or("");
        match STATUSES.iter().position(|s| *s == task_status) {
            Some(at) => counts[at] += 1,
            None => {
                other += 1;
                report.problems.push(format!(
                    "{slug}: task '{}' has no valid status::",
                    task.slug().unwrap_or("?")
                ));
            }
        }
        if task_status != "done"
            && let Some(blocked_by) = task.field("blocked_by")
        {
            let blockers: Vec<String> = blocked_by
                .value
                .split(',')
                .map(str::trim)
                .filter(|entry| {
                    entry
                        .strip_prefix("external:")
                        .is_some_and(|n| !n.trim().is_empty())
                })
                .map(str::to_owned)
                .collect();
            if !blockers.is_empty() {
                report.waiting.push(Waiting {
                    project: slug.to_owned(),
                    slug: task.slug().unwrap_or("?").to_owned(),
                    status: task_status.to_owned(),
                    blockers,
                });
            }
        }
    }
    let _ = other;
    report.projects.push(Project {
        slug: slug.to_owned(),
        status,
        counts,
    });
    scan_idle_logs(vault, slug, dir, today, &mut report.stale_logs);
    if !dir.join("notes").is_dir() {
        report.without_notes.push(slug.to_owned());
    }
}

fn scan_vault(report: &mut Report, vault: &Path, today: NaiveDate) {
    let medha_dir = vault.join("medha");
    let mut dirs: Vec<(String, PathBuf)> = std::fs::read_dir(&medha_dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| {
                    (
                        entry.file_name().to_string_lossy().into_owned(),
                        entry.path(),
                    )
                })
                .filter(|(name, path)| !name.starts_with('.') && path.is_dir())
                .collect()
        })
        .unwrap_or_default();
    dirs.sort();
    if !medha_dir.is_dir() {
        report.warnings.push(format!(
            "no medha/ folder in the vault: {}",
            medha_dir.display()
        ));
    }
    for (slug, dir) in &dirs {
        let pm = dir.join("project.md");
        if pm.is_file() {
            scan_project(report, vault, dir, slug, today);
        } else if pm.exists() {
            report
                .problems
                .push(format!("{slug}: project.md is not a readable file"));
        } else if dir.join("notes").is_dir() || dir.join("logs").is_dir() {
            report
                .problems
                .push(format!("{slug}: has notes/ or logs/ but no project.md"));
        } else {
            report.not_a_project.push(slug.clone());
        }
    }
    if medha_dir.is_dir()
        && report.projects.is_empty()
        && report.not_a_project.is_empty()
        && dirs.is_empty()
    {
        report
            .warnings
            .push(format!("no projects in {}", medha_dir.display()));
    }
}

fn scan_plugin(report: &mut Report, vault: &Path) {
    let manifest = vault
        .join(".obsidian")
        .join("plugins")
        .join("medha")
        .join("manifest.json");
    if !manifest.exists() {
        return;
    }
    if !manifest.is_file() {
        report.problems.push(format!(
            "plugin manifest is not a readable file: {}",
            manifest.display()
        ));
        report.plugin = Plugin::Broken;
        return;
    }
    let Ok(bytes) = std::fs::read(&manifest) else {
        report.problems.push(format!(
            "plugin manifest is not a readable file: {}",
            manifest.display()
        ));
        report.plugin = Plugin::Broken;
        return;
    };
    match serde_json::from_slice::<serde_json::Value>(&bytes) {
        Ok(serde_json::Value::Object(map)) => {
            let version = map
                .get("version")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            report.plugin = Plugin::Installed(version);
        }
        _ => {
            report.problems.push(format!(
                "invalid JSON in plugin manifest: {}",
                manifest.display()
            ));
            report.plugin = Plugin::Broken;
        }
    }
}

/// The vault when `--vault` is absent: the one `config.md` names, or the reason it cannot be used.
fn configured_vault(
    config_file: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, String> {
    if !config_file.is_file() {
        return Err(format!(
            "no readable config at {} (run /medha-init or write 'vault: <path>')",
            config_file.display()
        ));
    }
    let parsed = config::read_config(config_file, env)
        .map_err(|err| format!("no readable config at {err}"))?;
    let Some(vault) = parsed.default else {
        return Err(format!("no 'vault:' value in {}", config_file.display()));
    };
    if !vault.is_dir() {
        return Err(format!("vault not found: {}", vault.display()));
    }
    Ok(vault)
}

/// # Errors
/// [`MedhaError::Usage`] when `--vault` names a vault that does not exist or is not allowed;
/// with `--check`, also a cache that cannot be written.
pub fn run(
    cli: &Cli,
    args: &StatusArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let config_file = config::config_file(env)?;
    let mut report = Report::new(config_file.clone());

    let vault = match cli.vault.as_deref() {
        Some(explicit) => Some(config::resolve_vault(Some(explicit), env)?),
        None => match configured_vault(&config_file, env) {
            Ok(vault) => Some(vault),
            Err(problem) => {
                report.problems.push(problem);
                None
            }
        },
    };
    if let Some(vault) = &vault {
        report.vault = Some(vault.clone());
        scan_vault(&mut report, vault, clock.now().date());
        scan_plugin(&mut report, vault);
        if args.check {
            check::write(vault, args.stale_after, clock, env)?;
        }
    }

    let color = !cli.no_color
        && env("NO_COLOR").is_none_or(|value| value.is_empty())
        && std::io::stdout().is_terminal();
    let ok = report.problems.is_empty();
    let stdout = if cli.json {
        json_report(&report, ok)
    } else {
        text_report(&report, &Palette::new(color))
    };
    let stderr = if cli.json {
        String::new()
    } else {
        report
            .problems
            .iter()
            .map(|problem| format!("problem: {problem}\n"))
            .collect()
    };
    Ok(VerbOutput {
        stdout,
        stderr,
        exit_code: u8::from(!ok),
    })
}

fn count_map(counts: [usize; 5]) -> serde_json::Value {
    let map: serde_json::Map<String, serde_json::Value> = STATUSES
        .iter()
        .zip(counts)
        .map(|(name, n)| ((*name).to_owned(), json!(n)))
        .collect();
    serde_json::Value::Object(map)
}

fn json_report(report: &Report, ok: bool) -> String {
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

fn verdict(report: &Report, c: &Palette) -> String {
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

fn text_report(report: &Report, c: &Palette) -> String {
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

#[cfg(test)]
mod tests {
    use super::dated_entry;

    #[test]
    fn dated_entries() {
        assert!(dated_entry("- 2026-10-10 14:05 · created · x").is_some());
        assert!(dated_entry("## 2026-10-12 08:15 · archived · x").is_some());
        assert!(dated_entry("- 2026-10-10").is_some());
        assert!(dated_entry("- 2026-10-10x").is_none());
        assert!(dated_entry("- 2026-13-40 00:00").is_none());
        assert!(dated_entry("# Log 2026-10").is_none());
    }
}
