//! `medha acceptance`: what the command is, where it runs, and what the task
//! recorded about it before the work.
//!
//! Both halves of one receipt have to read `verify.md` the same way, or a pass
//! stamped by `verify` and a baseline stamped by `start` are about different
//! commands. This verb reports the pair and refuses the receipt when they differ.

use std::ffi::OsString;

use serde_json::json;

use crate::cli::{AcceptanceArgs, Cli};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::{
    VerbOutput, acceptance_command, block_of, io_failure, json_pretty, one_line, project_name,
    read_snapshot, resolve_target, run_dir,
};

/// What `start` writes when a person waives the baseline.
const WAIVED: &str = "waived · ";
/// What `start` writes when it could not measure one.
const SKIPPED: &str = "skipped · ";
const RED: &str = "red · ";
const GREEN: &str = "green · ";

/// The command a baseline line carries, between backticks.
fn recorded_command(baseline: &str) -> Option<&str> {
    let (_, rest) = baseline.split_once(" · `")?;
    rest.rsplit_once('`').map(|(command, _)| command)
}

/// # Errors
/// [`MedhaError::Verification`] when the baseline does not answer the command
/// the project declares now; [`MedhaError::Contract`] when the line is not one
/// `medha` wrote.
fn check(slug: &str, baseline: &str, command: &str) -> Result<(), MedhaError> {
    if baseline.is_empty() {
        return Err(MedhaError::Verification(format!(
            "{slug} has no **Baseline:** line: nothing recorded what the acceptance command said before the work"
        )));
    }
    if baseline.starts_with(WAIVED) {
        return Ok(());
    }
    if let Some(why) = baseline.strip_prefix(SKIPPED) {
        return Err(MedhaError::Verification(format!(
            "{slug}'s baseline was skipped ({why}): there is no half to compare"
        )));
    }
    if let Some(rest) = baseline.strip_prefix(RED) {
        let exit = rest.split(" · ").next().unwrap_or("");
        return Err(MedhaError::Verification(format!(
            "{slug}'s baseline is red ({exit}): the acceptance command failed before the work"
        )));
    }
    if baseline.starts_with(GREEN) {
        let recorded = recorded_command(baseline).unwrap_or("");
        if one_line(recorded, true) != one_line(&command.replace('`', "'"), true) {
            return Err(MedhaError::Verification(format!(
                "{slug}'s baseline was recorded for another command: {recorded}"
            )));
        }
        return Ok(());
    }
    Err(MedhaError::Contract(format!(
        "{slug} has a **Baseline:** line medha did not write: {baseline}"
    )))
}

/// # Errors
/// The [`MedhaError`] of whichever contract the call broke.
pub fn run(
    cli: &Cli,
    args: &AcceptanceArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let verify_md = project_dir.join("verify.md");
    if !verify_md.is_file() {
        return Err(MedhaError::Usage(format!(
            "no {}: the acceptance command is written by a person, not passed by the caller",
            verify_md.display()
        )));
    }
    let text = std::fs::read(&verify_md).map_err(|err| io_failure(&verify_md, &err))?;
    let Some(command_line) = acceptance_command(&String::from_utf8_lossy(&text)) else {
        return Err(MedhaError::Usage(format!(
            "{} has no 'command:' line",
            verify_md.display()
        )));
    };

    let doc = Document::from_bytes(&read_snapshot(file)?)?;
    let task = doc.find_task(slug)?.ok_or_else(|| {
        MedhaError::Failure(format!("task {slug} not found in {}", file.display()))
    })?;
    let status = task
        .status()
        .ok_or_else(|| {
            MedhaError::Contract(format!(
                "{slug} has no status:: field in {}",
                file.display()
            ))
        })?
        .to_owned();
    let baseline = block_of(task, &BlockKind::Baseline).to_owned();
    let dir = run_dir(project_dir, &doc);
    if !dir.is_dir() {
        return Err(MedhaError::Usage(format!(
            "run directory does not exist: {}",
            dir.display()
        )));
    }
    check(slug, &baseline, &command_line)?;

    let stdout = if cli.json {
        json_pretty(&json!({
            "baseline": baseline,
            "command": command_line,
            "path": file.display().to_string(),
            "project": project_name(&doc, project_dir),
            "run_dir": dir.display().to_string(),
            "slug": slug,
            "status": status,
        }))
    } else {
        format!(
            "{slug}: {command_line}\n   in {}\n   baseline: {baseline}\n",
            dir.display()
        )
    };
    Ok(VerbOutput::new(stdout, String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recorded_command_is_the_one_between_backticks() {
        let line = "green · exit 0 · abc1234 · 2026-12-10 12:00 · `cargo test --locked`";
        assert_eq!(recorded_command(line), Some("cargo test --locked"));
        assert_eq!(recorded_command("green · exit 0 · abc1234"), None);
    }

    #[test]
    fn a_receipt_needs_both_halves_of_one_command() {
        let command = "cargo test --locked";
        let green = "green · exit 0 · abc1234 · 2026-12-10 12:00 · `cargo test --locked`";
        assert!(check("x", green, command).is_ok());
        assert!(check("x", "waived · docs only · 2026-12-10 12:00", command).is_ok());
        for (baseline, want) in [
            ("", ""),
            (
                "skipped · no verify.md · 2026-12-10 12:00",
                "there is no half to compare",
            ),
            (
                "red · exit 1 · abc1234 · 2026-12-10 12:00 · `cargo test --locked`",
                "failed before the work",
            ),
            (
                "green · exit 0 · abc1234 · 2026-12-10 12:00 · `cargo test`",
                "recorded for another command",
            ),
        ] {
            let text = check("x", baseline, command)
                .err()
                .map(|err| err.to_string())
                .unwrap_or_default();
            assert!(text.contains(want), "{baseline}: {text}");
        }
    }
}
