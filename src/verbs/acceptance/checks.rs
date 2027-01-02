use std::ffi::OsString;

use serde_json::json;

use crate::cli::{AcceptanceArgs, Cli};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, checks};
use crate::lock::{self, LockOptions};
use crate::verbs::{VerbOutput, commit, json_pretty, project_name, read_snapshot, resolve_target};

pub(crate) fn frozen(project: &str, slug: &str, status: &str) -> MedhaError {
    MedhaError::Conflict(format!(
        "{slug} is {status}, not backlog: a **Check:** line is written before the work starts. \
         To start it again with the lines the task carries run: medha start {project} {slug} --resume"
    ))
}

pub(crate) fn existing(project: &str, slug: &str, status: &str) -> String {
    format!(
        "{slug} is already in the board ({status}): add its checks to the task with: \
         medha acceptance {project} {slug} --check \"<line>\""
    )
}

pub(crate) fn write(
    cli: &Cli,
    args: &AcceptanceArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let lines: Vec<&str> = args.check.iter().map(String::as_str).collect();
    let parsed =
        checks::parse_all(&lines).map_err(|why| MedhaError::Usage(format!("--check: {why}")))?;
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&target.project_dir, &options, env)?;
    let before = read_snapshot(&target.file)?;
    let mut doc = Document::from_bytes(&before)?;
    let (status, existing, project) = {
        let task = doc.require_task(&target.slug)?;
        let owned = |lines: Vec<&str>| lines.into_iter().map(str::to_owned).collect::<Vec<_>>();
        (
            task.status().unwrap_or_default().to_owned(),
            owned(checks::task_lines(task)),
            project_name(&doc, &target.project_dir),
        )
    };
    if status != "backlog" {
        return Err(frozen(&project, &target.slug, &status));
    }
    let mut all: Vec<&str> = existing.iter().map(String::as_str).collect();
    all.extend(lines.iter().copied());
    checks::parse_all(&all).map_err(|why| MedhaError::Usage(format!("--check: {why}")))?;
    for check in &parsed {
        doc.append_block(&target.slug, BlockKind::Check, &check.canonical())?;
    }
    commit(&target.file, doc.render_bytes(), Some(&before))?;

    let written: Vec<String> = parsed.iter().map(checks::Check::canonical).collect();
    let stdout = if cli.json {
        json_pretty(&json!({
            "checks": written,
            "path": target.file.display().to_string(),
            "project": project,
            "slug": target.slug,
            "status": status,
        }))
    } else {
        let mut text = format!("{}: {} check(s)\n", target.slug, written.len());
        for line in &written {
            text.push_str(&format!("  {line}\n"));
        }
        text
    };
    Ok(VerbOutput::new(stdout, String::new()))
}
