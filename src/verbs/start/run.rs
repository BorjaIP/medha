use std::ffi::OsString;
use std::path::Path;

use serde_json::json;

use crate::budget::Tier;
use crate::cli::{Cli, StartArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::text_safety::safe_text;
use crate::verbs::{
    VerbOutput, json_pretty, one_line, project_name, read_snapshot, resolve_target, stamp,
};

use super::checkout;
use super::questions;
use super::tier;
use super::{Begin, begin};

const SEGMENT: char = '\u{b7}';

fn carries(body: &str, prefix: &str) -> bool {
    body.split(SEGMENT).any(|part| {
        part.trim()
            .strip_prefix(prefix)
            .is_some_and(|value| !value.trim().is_empty())
    })
}

fn require_address(body: &str) -> Result<(), MedhaError> {
    let repo = carries(body, "repo ");
    let branch = carries(body, "branch ");
    if repo && branch {
        return Ok(());
    }
    let missing = match (repo, branch) {
        (false, false) => "no repo and no branch",
        (false, true) => "no repo",
        _ => "no branch",
    };
    Err(MedhaError::Usage(format!(
        "--run body names {missing}: a body carries a `repo <path>` segment and a `branch <name>` segment"
    )))
}

pub(crate) fn required_reason(
    raw: Option<&String>,
    flag: &str,
    tabs_too: bool,
) -> Result<Option<String>, MedhaError> {
    match raw {
        None => Ok(None),
        Some(text) => {
            let reason = one_line(text, tabs_too);
            if reason.is_empty() {
                Err(MedhaError::Usage(format!("{flag} needs a reason")))
            } else {
                Ok(Some(reason))
            }
        }
    }
}

pub fn run(
    cli: &Cli,
    args: &StartArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let now = stamp(clock);
    let override_reason = required_reason(args.override_wip.as_ref(), "--override-wip", false)?;
    let waiver = required_reason(args.no_baseline.as_ref(), "--no-baseline", true)?;
    let escalate = required_reason(args.escalate.as_ref(), "--escalate", false)?;
    let worktree = args.worktree.as_deref().map(str::trim);
    if let Some(path) = worktree
        && (!Path::new(path).is_absolute() || path.contains(['\n', '\r']))
    {
        return Err(MedhaError::Usage(
            "--worktree needs an absolute path on one line".to_owned(),
        ));
    }
    if args.project.is_some() && args.third.is_some() {
        return Err(MedhaError::Usage(
            "with --project, the run body is --run, not a third argument".to_owned(),
        ));
    }
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let guard = lock::acquire_with(project_dir, &options, env)?;
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    if !args.resume && doc.find_task(slug)?.and_then(|task| task.status()) == Some("in-progress") {
        return Err(MedhaError::Conflict(format!(
            "{slug} is already in progress (pass --resume to take it over)"
        )));
    }
    questions::record(&mut doc, slug, &args.ask, &args.answer)?;
    let body = args
        .run
        .as_deref()
        .or(args.third.as_deref())
        .map(|body| safe_text(&one_line(body, false)))
        .filter(|body| !body.is_empty())
        .unwrap_or_default();
    if !body.is_empty() {
        require_address(&body)?;
    }
    let harness = crate::harness::token(args.harness.as_deref(), env)?;
    let placement = tier::place(
        &doc,
        slug,
        project_dir,
        args.tier.as_deref(),
        escalate,
        &harness,
    )?;
    let checkout = if carries(&body, "checkout:") {
        String::new()
    } else {
        checkout::checkout_token(project_dir, &doc)
    };
    let run_body = if body.starts_with("started ") {
        format!("{body} · {harness}{}{checkout}", placement.segment)
    } else if body.is_empty() {
        format!("started {now} · {harness}{}{checkout}", placement.segment)
    } else {
        format!(
            "started {now} · {body} · {harness}{}{checkout}",
            placement.segment
        )
    };
    let began = begin(
        &Begin {
            file,
            project_dir,
            slug,
            before: &before,
            run_body: &run_body,
            worktree,
            override_reason: override_reason.as_deref(),
            waiver: waiver.as_deref(),
            quiet: cli.json,
            now: &now,
            options: &options,
        },
        &mut doc,
        guard,
        env,
    )?;

    let task = doc.require_task(slug)?;
    let rejected: Vec<String> = task
        .blocks_of(&BlockKind::Rejected)
        .map(|block| block.value.clone())
        .collect();
    let run_value = task
        .last_block(&BlockKind::Run)
        .map(|block| block.value.clone())
        .unwrap_or_default();

    let stdout = if cli.json {
        json_pretty(&json!({
            "baseline": began.baseline,
            "changed": began.changed || began.baseline.is_some(),
            "override_wip_logged": began.override_logged,
            "path": file.display().to_string(),
            "project": project_name(&doc, project_dir),
            "rejected_before": rejected,
            "run": run_value,
            "slug": slug,
            "status": "in-progress",
            "tier_actual": placement.actual.map(Tier::as_str),
            "tier_requested": placement.requested.map(Tier::as_str),
        }))
    } else {
        let mut out = String::new();
        if let Some(baseline) = &began.baseline {
            out.push_str(&format!("baseline: {baseline}\n"));
        }
        for value in &rejected {
            out.push_str(&format!("rejected before: {value}\n"));
        }
        if let (Some(requested), Some(actual)) = (placement.requested, placement.actual) {
            out.push_str(&format!("tier: {requested}>{actual}\n"));
        }
        out.push_str(&format!("started: {slug} ({})\n", file.display()));
        out
    };
    Ok(VerbOutput::new(stdout, began.stderr))
}

#[cfg(test)]
mod tests {
    use super::require_address;
    use crate::error::MedhaError;

    fn refusal(body: &str) -> MedhaError {
        match require_address(body) {
            Err(err) => err,
            Ok(()) => MedhaError::Failure(format!("{body} was accepted")),
        }
    }

    #[test]
    fn a_body_needs_a_repo_and_a_branch() {
        let address = "started 2026-12-01 09:00 · ended · repo /r · branch main";
        assert!(require_address(address).is_ok());
        for body in [
            "error: the following required arguments were not provided",
            "agent lilith · text",
        ] {
            let err = refusal(body);
            assert_eq!(err.code(), 2);
            assert!(
                err.to_string().contains("names no repo and no branch"),
                "{err}"
            );
        }
        for (body, missing) in [
            ("started 2026-12-01 09:00 · repo /r", "names no branch"),
            ("started 2026-12-01 09:00 · branch main", "names no repo"),
            (
                "started 2026-12-01 09:00 · repo  · branch main",
                "names no repo",
            ),
        ] {
            let err = refusal(body);
            assert!(err.to_string().contains(missing), "{err}");
        }
    }
}
