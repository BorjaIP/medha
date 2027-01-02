use std::ffi::OsString;
use std::fs::File;
use std::time::Instant;

use serde_json::json;

use crate::atomic::write_atomic;
use crate::cli::{Cli, VerifyArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions, sha256_hex_32};
use crate::verbs::{
    VerbOutput, acceptance_command, command_trust, commit, field_of, git_output, io_failure,
    json_pretty, project_name, read_snapshot, resolve_target, run_dir, stamp,
};

pub(crate) mod checkout;
mod ci;
pub(crate) use ci::for_run;
mod command;
pub(crate) mod contract;
pub(crate) mod detect;
mod diff;
mod receipt;
pub(crate) mod section;
pub(crate) mod stacks;
mod trace;

use checkout::{branch_note, checkout_of};
use command::{run_command, timeout_secs};
use contract::{approve_hint, propose_hint};
pub(crate) use diff::glob_matches;
use diff::{changed_files, judged};
pub(crate) use receipt::{receipt_of, run_is_open, with_confidence, with_ended, without_receipt};
use trace::Run as TraceRun;

pub(super) fn valid_script(script: &str) -> bool {
    !script.is_empty()
        && script
            .chars()
            .all(|c| c.is_alphanumeric() || "_./-".contains(c))
}

#[allow(clippy::too_many_lines)]
pub fn run(
    cli: &Cli,
    args: &VerifyArgs,
    clock: &dyn Clock,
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
            "no {}: the acceptance command is written by a person, not passed by the caller{}",
            verify_md.display(),
            propose_hint(project_dir)
        )));
    }
    let text = std::fs::read(&verify_md).map_err(|err| io_failure(&verify_md, &err))?;
    let text = String::from_utf8_lossy(&text);
    let Some(command_line) = acceptance_command(&text) else {
        return Err(MedhaError::Usage(format!(
            "{} has no 'command:' line{}",
            verify_md.display(),
            propose_hint(project_dir)
        )));
    };
    if let Err(why) = command_trust(&text) {
        return Err(MedhaError::Untrusted(format!(
            "refusing to verify {slug}: {why}.\n  \
             A person writes the acceptance command; an agent may ask for verification, \
             not choose what it means.\n  \
             The file is {}{}",
            verify_md.display(),
            approve_hint(project_dir)
        )));
    }

    let doc = Document::from_bytes(&read_snapshot(file)?)?;
    let task = doc.find_task(slug)?.ok_or_else(|| {
        MedhaError::Failure(format!("task {slug} not found in {}", file.display()))
    })?;
    if task
        .blocks_of(&BlockKind::Trace)
        .any(|block| block.value.contains("sessions/"))
    {
        return Err(MedhaError::ReviewCap(format!(
            "refusing to verify {slug}: its **Trace:** points into sessions/.\n  \
             A harvested transcript is testimony, not evidence. Trace the commit."
        )));
    }
    match task.status() {
        None => {
            return Err(MedhaError::Contract(format!(
                "{slug} has no status:: field in {}",
                file.display()
            )));
        }
        Some("done") => {
            return Err(MedhaError::Conflict(format!(
                "{slug} is already done; refusing to re-verify"
            )));
        }
        Some("backlog") => {
            return Err(MedhaError::Refusal(format!(
                "{slug} is in backlog; start it first"
            )));
        }
        Some(_) => {}
    }
    let touch = field_of(task, "touch").to_owned();
    let command_line = match field_of(task, "verify") {
        "" => command_line,
        extra if valid_script(extra) => format!("({command_line}) && ({extra})"),
        extra => {
            return Err(MedhaError::Usage(format!(
                "verify:: must be one word naming a script (letters, digits and _ . / -): {extra}"
            )));
        }
    };
    let dir = checkout_of(task, run_dir(project_dir, &doc), env)?;
    if !dir.is_dir() {
        return Err(MedhaError::Usage(format!(
            "run directory does not exist: {}",
            dir.display()
        )));
    }

    let branch_note = branch_note(task, &dir)?;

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

    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(project_dir, &options, env)?;
    let log_path = verify_dir.join(format!("{slug}.log"));
    write_atomic(&log_path, &log_bytes)?;
    let ended = stamp(clock);
    trace::append(
        &verify_md,
        &TraceRun {
            ts: &ended,
            slug,
            command: &command_line,
            rc,
            seconds,
            sha_token: &sha_token,
            digest: &digest,
            outcome,
        },
    )?;
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let run_value = doc
        .require_task(slug)?
        .last_block(&BlockKind::Run)
        .map(|block| without_receipt(&block.value));
    match run_value {
        Some(run) => {
            let line = with_ended(&format!("{run} · outcome {outcome}{receipt}"), &ended);
            doc.upsert_last_block(slug, BlockKind::Run, &line)?;
        }
        None => {
            let line = with_ended(
                &format!("verified {ended} · outcome {outcome}{receipt}"),
                &ended,
            );
            doc.append_block(slug, BlockKind::Run, &line)?;
        }
    }
    commit(file, doc.render_bytes(), Some(&before))?;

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
