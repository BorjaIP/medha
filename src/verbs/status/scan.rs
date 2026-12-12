use std::ffi::OsString;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;

use super::model::{Plugin, Project, Report, StaleLog, Waiting};
use super::{IDLE_DAYS, STATUSES};
use crate::config;
use crate::ledger::Document;

/// `- YYYY-MM-DD` or `## YYYY-MM-DD` at the start of a line, then a space or the end.
pub(super) fn dated_entry(line: &str) -> Option<NaiveDate> {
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

pub(super) fn scan_idle_logs(
    vault: &Path,
    slug: &str,
    dir: &Path,
    today: NaiveDate,
    out: &mut Vec<StaleLog>,
) {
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

pub(super) fn scan_project(
    report: &mut Report,
    vault: &Path,
    dir: &Path,
    slug: &str,
    today: NaiveDate,
) {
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

pub(super) fn scan_vault(report: &mut Report, vault: &Path, today: NaiveDate) {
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

pub(super) fn scan_plugin(report: &mut Report, vault: &Path) {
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
pub(super) fn configured_vault(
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
