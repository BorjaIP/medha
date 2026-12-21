use std::ffi::OsString;

use crate::budget::{Budget, parse_budget};
use crate::cli::{Cli, RunArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::lock::{self, LockOptions};
use crate::paths::state_file;
use crate::verbs::log::{Prepared, append_event_locked, month_of, prepare_event};
use crate::verbs::{Target, VerbOutput, block, dir_of, find_project_in_vault, run_dir, stamp};
use crate::worktree;

mod digest;
mod fault;
mod gate;
mod select;
mod stops;
mod text;
mod worker;

use gate::{RunLease, acceptance_ready, resolve_base};
use select::{caps_a_run, ordered, repo_root, review_state, same_repo, schedule, skip_reason};
use stops::Stop;
use worker::{Ctx, Verdict, work};

const USAGE: &str = "usage: medha run --project P [--tasks N] [--budget SPEC] [--base BRANCH] [--no-pr] [--no-digest] [--dry-run] (--harness LABEL [--model ID] | -- <command...>)";

fn record(
    cli: &Cli,
    dir: &std::path::Path,
    now: &str,
    event: (&str, &str, &str),
    env: &dyn Fn(&str) -> Option<OsString>,
) -> String {
    let (name, slug, text) = event;
    let Prepared::Line { line, .. } = prepare_event(now, name, slug, Some(text)) else {
        return String::new();
    };
    let written = LockOptions::from_env(env, cli.wait.as_deref())
        .map_err(MedhaError::from)
        .and_then(|options| lock::acquire_with(dir, &options, env).map_err(MedhaError::from))
        .and_then(|_guard| append_event_locked(dir, month_of(now), &line));
    match written {
        Ok(_) => String::new(),
        Err(err) => format!("medha: warning: the {name} event of {slug} was not logged: {err}\n"),
    }
}

fn run_id(now: &str, env: &dyn Fn(&str) -> Option<OsString>) -> String {
    match env("MEDHA_RUN").filter(|value| !value.is_empty()) {
        Some(value) => value.to_string_lossy().into_owned(),
        None => {
            let digits: String = now.chars().filter(char::is_ascii_digit).collect();
            let short = digits
                .get(digits.len().saturating_sub(6)..)
                .unwrap_or(&digits);
            format!("run-{short}-{}", std::process::id())
        }
    }
}

pub fn run(
    cli: &Cli,
    args: &RunArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let command = match (&args.harness, args.command.is_empty()) {
        (Some(label), true) => {
            let driver = config::read_drivers(env)?
                .into_iter()
                .find(|d| d.name == *label)
                .ok_or_else(|| {
                    MedhaError::Usage(format!("config.md: driver not declared: {label}"))
                })?;
            if driver.argv.iter().any(|arg| arg.contains("{model}"))
                && args
                    .model
                    .as_deref()
                    .is_none_or(|model| model.trim().is_empty())
            {
                return Err(MedhaError::Usage(format!("{label} needs --model")));
            }
            driver.argv
        }
        (None, false) => args.command.clone(),
        _ => return Err(MedhaError::Usage(USAGE.to_owned())),
    };
    if args.tasks == 0 {
        return Err(MedhaError::Usage("--tasks needs at least 1".to_owned()));
    }
    let fallback = match args.budget.as_deref() {
        Some(spec) => parse_budget(spec).map_err(MedhaError::Usage)?,
        None => Budget::default(),
    };
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let file = find_project_in_vault(&vault, &args.project)?;
    let project_dir = dir_of(&file);
    let repo = repo_root()?;
    let doc = Document::read_file(&file)?;
    if !same_repo(&repo, &run_dir(&project_dir, &doc)) {
        return Err(MedhaError::Usage(format!(
            "the repo: of {} does not name the repository of this directory ({})",
            file.display(),
            repo.display()
        )));
    }
    let has_fallback = caps_a_run(&fallback);
    if args.dry_run {
        let plan = schedule(&doc, &args.project, &repo, has_fallback, args.tasks);
        return Ok(VerbOutput::new(plan, String::new()));
    }

    acceptance_ready(&project_dir)?;
    let base = resolve_base(&repo, args.base.as_deref())?;
    let now = stamp(clock);
    let _lease = RunLease::take(&project_dir, &now)?;
    let id = run_id(&now, env);
    let mut stderr = record(
        cli,
        &project_dir,
        &now,
        (
            "run-started",
            "-",
            &format!("run {id} · up to {} task(s)", args.tasks),
        ),
        env,
    );
    let mut rows = Vec::new();
    let mut ctx = Ctx {
        spend: Vec::new(),
        command,
        cli,
        args,
        clock,
        env,
        repo: &repo,
        run_id: &id,
        fallback,
        base: &base,
    };
    let stop_file = state_file(&project_dir, "stop");
    let (mut report, mut seen, mut attempted) = (String::new(), Vec::<String>::new(), 0);
    let (mut reviewed, mut blocked) = (0usize, 0usize);
    let stop = loop {
        if lock::is_interrupted() {
            break Stop::Interrupted;
        }
        if stop_file.exists() {
            break Stop::Halted;
        }
        if attempted >= args.tasks {
            break Stop::Tasks(attempted);
        }
        let doc = Document::read_file(&file)?;
        let Some(pick) = ordered(&doc)
            .into_iter()
            .find(|pick| !seen.contains(&pick.slug))
        else {
            break Stop::Drained;
        };
        seen.push(pick.slug.clone());
        if !worktree::is_task_slug(&pick.slug) {
            let target = Target {
                file: file.clone(),
                project_dir: project_dir.clone(),
                slug: pick.slug,
            };
            match block::apply(
                cli,
                &target,
                select::INVALID_SLUG,
                block::Policy::BacklogOnly,
                env,
            ) {
                Ok(_) => report.push_str(&format!(
                    "blocked: {}; execution skipped\n",
                    select::INVALID_SLUG
                )),
                Err(err) => stderr.push_str(&format!("could not block invalid slug: {err}\n")),
            }
            continue;
        }
        if let Some(why) = skip_reason(&pick, has_fallback) {
            rows.push((pick.slug.clone(), Verdict::Skipped(why.clone())));
            report.push_str(&format!("{}: {why}\n", pick.slug));
            continue;
        }
        let (in_review, cap) = review_state(&doc);
        if in_review >= cap {
            break Stop::ReviewCap { in_review, cap };
        }
        let (verdict, warning) = work(&mut ctx, &pick);
        rows.push((pick.slug.clone(), verdict.clone()));
        stderr.push_str(&warning);
        let now = stamp(clock);
        let (name, detail) = match verdict {
            Verdict::NoSlot => {
                break Stop::ReviewCap {
                    in_review: cap,
                    cap,
                };
            }
            Verdict::Skipped(why) => {
                report.push_str(&format!("{}: skipped: {why}\n", pick.slug));
                continue;
            }
            Verdict::Interrupted(state) => {
                report.push_str(&format!("{}: interrupted ({state})\n", pick.slug));
                break Stop::Interrupted;
            }
            Verdict::Stuck(state) => {
                report.push_str(&format!("{}: {state}\n", pick.slug));
                break Stop::Stuck;
            }
            Verdict::Review(trace) => {
                reviewed += 1;
                ("review", trace)
            }
            Verdict::Blocked(reason) => {
                blocked += 1;
                ("blocked", reason)
            }
        };
        attempted += 1;
        report.push_str(&format!("{}: {name} ({detail})\n", pick.slug));
        stderr.push_str(&record(
            cli,
            &project_dir,
            &now,
            (name, &pick.slug, &format!("run {id} · {detail}")),
            env,
        ));
    };
    let mut out = stop.finish(report, reviewed, blocked);
    out.stderr = stderr;
    digest::finish(&ctx, &file, &now, &rows, &mut out);
    Ok(out)
}
