use std::ffi::OsString;

use serde_json::json;

use crate::cli::{AcceptanceArgs, Cli};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::verify::contract::propose_hint;
use crate::verbs::verify::section;
use crate::verbs::{
    VerbOutput, acceptance_command, block_of, io_failure, json_pretty, one_line, project_name,
    read_snapshot, resolve_target, run_dir,
};

const WAIVED: &str = "waived · ";
const SKIPPED: &str = "skipped · ";
const RED: &str = "red · ";
const GREEN: &str = "green · ";

fn recorded_command(baseline: &str) -> Option<&str> {
    let (_, rest) = baseline.split_once(" · `")?;
    rest.rsplit_once('`').map(|(command, _)| command)
}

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

mod approval;
pub(crate) mod checks;

pub fn run(
    cli: &Cli,
    args: &AcceptanceArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    if !args.check.is_empty() {
        return checks::write(cli, args, env);
    }
    if args.propose {
        return approval::propose(cli, args, clock, env);
    }
    if args.approve {
        return approval::approve(cli, args, clock, env);
    }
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
            "no {}: the acceptance command is written by a person, not passed by the caller{}",
            verify_md.display(),
            propose_hint(project_dir)
        )));
    }
    let text = std::fs::read(&verify_md).map_err(|err| io_failure(&verify_md, &err))?;
    let text = String::from_utf8_lossy(&text).into_owned();
    let checks = section::parse(&text);
    let command_line = acceptance_command(&text);
    if command_line.is_none() && checks.is_empty() {
        return Err(MedhaError::Usage(format!(
            "{} has no 'command:' line{}",
            verify_md.display(),
            propose_hint(project_dir)
        )));
    }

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
    if let Some(command) = &command_line {
        check(slug, &baseline, command)?;
    }

    let checks_json: Vec<_> = checks
        .iter()
        .map(|item| {
            json!({
                "id": item.id,
                "kind": item.kind,
                "line": item.line,
                "run": item.run,
            })
        })
        .collect();
    let stdout = if cli.json {
        json_pretty(&json!({
            "baseline": baseline,
            "checks": checks_json,
            "command": command_line.clone().unwrap_or_default(),
            "path": file.display().to_string(),
            "project": project_name(&doc, project_dir),
            "run_dir": dir.display().to_string(),
            "slug": slug,
            "status": status,
        }))
    } else {
        let headline = match &command_line {
            Some(command) => format!("{slug}: {command}"),
            None => format!(
                "{slug}: no 'command:' line; {} proposed check(s)",
                checks.len()
            ),
        };
        let mut out = format!(
            "{headline}\n   in {}\n   baseline: {baseline}\n",
            dir.display()
        );
        for item in &checks {
            out.push_str(&format!("   - {}\n", item.line));
        }
        out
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
