use std::ffi::OsString;

use serde_json::json;

use crate::cli::{Cli, VerifyArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::verbs::{VerbOutput, git_output, io_failure, json_pretty, project_name};

pub(crate) mod checkout;
mod checks;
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
        text,
        merged,
        script,
        touch,
        dir,
        branch_note,
        doc,
    } = gate::open(cli, args, env)?;
    let task = doc.require_task(&slug)?;
    let (file, slug, project_dir) = (&file, &slug, &project_dir);
    let plan = checks::plan(&text, task, &merged, &script)?;

    if args.dry_run {
        let stdout = if cli.json {
            json_pretty(&json!({
                "checks": checks::listing(&plan),
                "command": plan.label,
                "dry_run": true,
                "run_dir": dir.display().to_string(),
                "slug": slug,
            }))
        } else if plan.legacy {
            format!("would run in {}:\n  {}\n", dir.display(), plan.label)
        } else {
            let mut out = format!("would run in {}:\n", dir.display());
            for line in checks::listing(&plan) {
                out.push_str(&format!("  {line}\n"));
            }
            out
        };
        return Ok(VerbOutput::new(stdout, String::new()));
    }

    if let Some(frozen) = checks::drift(task, &plan.digest) {
        return Err(MedhaError::Untrusted(format!(
            "refusing to verify {slug}: its checks changed after it started (frozen {frozen}, now {}).\n  \
             A person freezes them again with: medha start {} {slug} --resume",
            plan.digest,
            project_name(&doc, project_dir)
        )));
    }

    let verify_dir = project_dir.join(".verify");
    std::fs::create_dir_all(&verify_dir).map_err(|err| io_failure(&verify_dir, &err))?;
    let ran = checks::run(&plan, &dir, &verify_dir, slug, env)?;
    let mut rc = ran.rc;
    let held = checks::ok(&ran);

    let mut stderr = branch_note.unwrap_or_default();
    stderr.push_str(&checks::skipped(&ran));
    let mut offending: Vec<String> = Vec::new();
    if held && !touch.is_empty() {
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
    let outcome = if held && offending.is_empty() {
        "passed"
    } else {
        "failed"
    };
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
    let checks = checks::segment(&plan, &ran);
    let receipt = receipt_of(
        &sha_token,
        diff.as_deref(),
        confidence,
        &offending,
        checks.as_deref(),
    );

    let doc = record::write(
        &record::Record {
            file,
            project_dir,
            verify_dir: &verify_dir,
            verify_md: &verify_md,
            slug,
            label: &plan.label,
            contract: &plan.contract,
            rc,
            seconds: ran.seconds,
            sha_token: &sha_token,
            log: &ran,
            outcome,
            receipt: &receipt,
        },
        clock,
        cli.wait.as_deref(),
        env,
    )?;

    if !ran.log.is_empty() {
        let text = String::from_utf8_lossy(&ran.log);
        let lines: Vec<&str> = text.lines().collect();
        let what = if plan.legacy {
            "the acceptance command"
        } else {
            "the checks"
        };
        stderr.push_str(&format!("--- last lines of {what} ---\n"));
        for line in &lines[lines.len().saturating_sub(15)..] {
            stderr.push_str(line);
            stderr.push('\n');
        }
    }
    let digest = &ran.digest;
    let stdout = if cli.json {
        json_pretty(&json!({
            "boundary_violations": offending,
            "checks": checks::rows(&ran),
            "confidence": confidence,
            "contract": plan.contract,
            "diff": diff,
            "dry_run": false,
            "exit_code": rc,
            "log_path": format!(".verify/{slug}.log"),
            "log_sha256": digest,
            "outcome": outcome,
            "path": file.display().to_string(),
            "project": project_name(&doc, project_dir),
            "seconds": ran.seconds,
            "sha": sha_token,
            "slug": slug,
        }))
    } else {
        let tally = checks
            .as_ref()
            .map_or(String::new(), |counts| format!(", checks {counts}"));
        format!(
            "{slug}: {outcome} in {}s (rc={rc}{tally}, log .verify/{slug}.log, sha {digest})\n\
             {slug}: judged {sha_token}{}\n",
            ran.seconds,
            diff.as_ref().map_or(String::new(), |d| format!(" {d}"))
        )
    };
    Ok(VerbOutput {
        stdout,
        stderr,
        exit_code: if outcome == "passed" { 0 } else { 5 },
    })
}
