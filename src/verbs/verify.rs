use std::ffi::OsString;
use std::fs::File;
use std::time::Instant;

use serde_json::json;

use crate::cli::{Cli, VerifyArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::lock::sha256_hex_32;
use crate::verbs::{VerbOutput, git_output, io_failure, json_pretty, project_name};

pub(crate) mod checkout;
mod ci;
pub(crate) use ci::for_run;
mod command;
pub(crate) mod contract;
pub(crate) mod detect;
mod diff;
mod gate;
mod receipt;
mod record;
pub(crate) mod section;
pub(crate) mod stacks;
mod trace;

use command::{run_command, timeout_secs};
pub(crate) use diff::glob_matches;
use diff::{changed_files, judged};
pub(super) use gate::valid_script;
pub(crate) use receipt::{receipt_of, run_is_open, with_confidence, with_ended, without_receipt};

pub fn run(
    cli: &Cli,
    args: &VerifyArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let gate::Gate {
        file,
        slug,
        project_dir,
        verify_md,
        command_line,
        touch,
        dir,
        branch_note,
        doc,
    } = gate::open(cli, args, env)?;
    let task = doc.require_task(&slug)?;
    let (file, slug, project_dir) = (&file, &slug, &project_dir);

    if args.dry_run {
        let stdout = if cli.json {
            json_pretty(&json!({
                "command": command_line,
                "dry_run": true,
                "run_dir": dir.display().to_string(),
                "slug": slug,
            }))
        } else {
            format!("would run in {}:\n  {command_line}\n", dir.display())
        };
        return Ok(VerbOutput::new(stdout, String::new()));
    }

    let verify_dir = project_dir.join(".verify");
    std::fs::create_dir_all(&verify_dir).map_err(|err| io_failure(&verify_dir, &err))?;
    let scratch = verify_dir.join(format!(".{slug}.{}.tmp", std::process::id()));
    let log = File::create(&scratch).map_err(|err| io_failure(&scratch, &err))?;
    let started = Instant::now();
    let ran = run_command(&command_line, &dir, log, timeout_secs(env));
    let seconds = started.elapsed().as_secs();
    let log_bytes = std::fs::read(&scratch).map_err(|err| io_failure(&scratch, &err));
    let _ = std::fs::remove_file(&scratch);
    let (mut rc, log_bytes) = (ran?, log_bytes?);
    let digest: String = sha256_hex_32(&log_bytes).chars().take(12).collect();

    let mut stderr = branch_note.unwrap_or_default();
    let mut offending: Vec<String> = Vec::new();
    if rc == 0 && !touch.is_empty() {
        if git_output(&dir, &["rev-parse", "--git-dir"]).is_none() {
            return Err(MedhaError::Usage(format!(
                "{slug} declares touch:: but {} is not a git repository",
                dir.display()
            )));
        }
        let globs: Vec<&str> = touch.split(',').filter(|glob| !glob.is_empty()).collect();
        offending = changed_files(&dir)
            .into_iter()
            .filter(|path| {
                !globs
                    .iter()
                    .any(|glob| glob_matches(glob.as_bytes(), path.as_bytes()))
            })
            .collect();
        if !offending.is_empty() {
            rc = 1;
            stderr.push_str(&format!(
                "{slug} changed files outside touch::{touch}: {}\n",
                offending.join(" ")
            ));
        }
    }
    let outcome = if rc == 0 { "passed" } else { "failed" };
    let (sha_token, diff) = judged(&dir);
    if diff.is_none() {
        stderr.push_str(&format!(
            "note: {} has no git commit; stamping sha:none\n",
            dir.display()
        ));
    }
    let scored = match &diff {
        Some(diff) => format!("outcome {outcome} · {sha_token} · {diff}"),
        None => format!("outcome {outcome} · {sha_token}"),
    };
    let confidence = crate::score::of(&dir, &scored, task).value;
    let receipt = receipt_of(&sha_token, diff.as_deref(), confidence, &offending);

    let doc = record::write(
        &record::Record {
            file,
            project_dir,
            verify_dir: &verify_dir,
            verify_md: &verify_md,
            slug,
            command_line: &command_line,
            rc,
            seconds,
            log_bytes: &log_bytes,
            sha_token: &sha_token,
            digest: &digest,
            outcome,
            receipt: &receipt,
        },
        clock,
        cli.wait.as_deref(),
        env,
    )?;

    if !log_bytes.is_empty() {
        let text = String::from_utf8_lossy(&log_bytes);
        let lines: Vec<&str> = text.lines().collect();
        stderr.push_str("--- last lines of the acceptance command ---\n");
        for line in &lines[lines.len().saturating_sub(15)..] {
            stderr.push_str(line);
            stderr.push('\n');
        }
    }
    let stdout = if cli.json {
        json_pretty(&json!({
            "boundary_violations": offending,
            "confidence": confidence,
            "diff": diff,
            "dry_run": false,
            "exit_code": rc,
            "log_path": format!(".verify/{slug}.log"),
            "log_sha256": digest,
            "outcome": outcome,
            "path": file.display().to_string(),
            "project": project_name(&doc, project_dir),
            "seconds": seconds,
            "sha": sha_token,
            "slug": slug,
        }))
    } else {
        format!(
            "{slug}: {outcome} in {seconds}s (rc={rc}, log .verify/{slug}.log, sha {digest})\n{slug}: judged {sha_token}{}\n",
            diff.as_ref().map_or(String::new(), |d| format!(" {d}"))
        )
    };
    Ok(VerbOutput {
        stdout,
        stderr,
        exit_code: if rc == 0 { 0 } else { 5 },
    })
}
