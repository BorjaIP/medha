//! `medha status`: a read-only health report for the configured vault.
//!
//! A folder is a project only
//! when it holds a `project.md`; a folder with `notes/` or `logs/` and no board
//! is a lost project (a problem), anything else (`sessions/`) is not a project.
//! No lock, and nothing written without `--check`.

use std::ffi::OsString;
use std::io::IsTerminal;

use crate::cli::{Cli, StatusArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::verbs::VerbOutput;

mod check;
mod model;
mod render;
mod scan;

/// An open Run older than this is a claim nobody is working on.
pub const STALE_AFTER_HOURS: u32 = 12;

const STATUSES: [&str; 5] = ["backlog", "in-progress", "review", "done", "blocked"];
/// A log whose last entry is older than this many days is idle.
const IDLE_DAYS: i64 = 31;

use model::Report;
use render::{Palette, json_report, text_report};
use scan::{configured_vault, scan_plugin, scan_vault};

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

#[cfg(test)]
mod tests {
    use super::scan::dated_entry;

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
