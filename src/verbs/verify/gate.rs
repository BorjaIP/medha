use std::ffi::OsString;
use std::path::PathBuf;

use crate::cli::{Cli, VerifyArgs};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::{
    acceptance_command, command_trust, field_of, io_failure, read_snapshot, resolve_target, run_dir,
};

use super::checkout::{branch_note, checkout_of};
use super::contract::{approve_hint, propose_hint};

pub(super) struct Gate {
    pub(super) file: PathBuf,
    pub(super) slug: String,
    pub(super) project_dir: PathBuf,
    pub(super) verify_md: PathBuf,
    pub(super) text: String,
    pub(super) merged: String,
    pub(super) script: String,
    pub(super) touch: String,
    pub(super) dir: PathBuf,
    pub(super) branch_note: Option<String>,
    pub(super) doc: Document,
}

pub(crate) fn valid_script(script: &str) -> bool {
    !script.is_empty()
        && script
            .chars()
            .all(|c| c.is_alphanumeric() || "_./-".contains(c))
}

pub(super) fn open(
    cli: &Cli,
    args: &VerifyArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Gate, MedhaError> {
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let (file, slug, project_dir) = (target.file, target.slug, target.project_dir);
    let verify_md = project_dir.join("verify.md");
    if !verify_md.is_file() {
        return Err(MedhaError::Usage(format!(
            "no {}: the acceptance command is written by a person, not passed by the caller{}",
            verify_md.display(),
            propose_hint(&project_dir)
        )));
    }
    let text = std::fs::read(&verify_md).map_err(|err| io_failure(&verify_md, &err))?;
    let text = String::from_utf8_lossy(&text).into_owned();
    let section = crate::ledger::checks::project_lines(&text);
    if acceptance_command(&text).is_none() && section.is_empty() {
        return Err(MedhaError::Usage(format!(
            "{} has no 'command:' line and no '## Checks' item{}",
            verify_md.display(),
            propose_hint(&project_dir)
        )));
    }
    let command_line = acceptance_command(&text).unwrap_or_default();
    if let Err(why) = command_trust(&text) {
        return Err(MedhaError::Untrusted(format!(
            "refusing to verify {slug}: {why}.\n  \
             A person writes the acceptance command; an agent may ask for verification, \
             not choose what it means.\n  \
             The file is {}{}",
            verify_md.display(),
            approve_hint(&project_dir)
        )));
    }

    let doc = Document::from_bytes(&read_snapshot(&file)?)?;
    let task = doc.find_task(&slug)?.ok_or_else(|| {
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
    let script = match field_of(task, "verify") {
        "" => String::new(),
        extra if valid_script(extra) => extra.to_owned(),
        extra => {
            return Err(MedhaError::Usage(format!(
                "verify:: must be one word naming a script (letters, digits and _ . / -): {extra}"
            )));
        }
    };
    let merged = match (command_line.is_empty(), script.is_empty()) {
        (true, _) => script.clone(),
        (false, true) => command_line.clone(),
        (false, false) => format!("({command_line}) && ({script})"),
    };
    let dir = checkout_of(task, run_dir(&project_dir, &doc), env)?;
    if !dir.is_dir() {
        return Err(MedhaError::Usage(format!(
            "run directory does not exist: {}",
            dir.display()
        )));
    }

    let branch_note = branch_note(task, &dir)?;

    Ok(Gate {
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
    })
}
