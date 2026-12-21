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
use crate::verbs::{VerbOutput, dir_of, find_project_in_vault, run_dir, stamp};
use crate::worktree;

mod digest;
mod fault;
mod gate;
mod journal;
mod orphan;
mod publish;
mod recipe;
mod recovery;
mod select;
mod stops;
mod text;
mod worker;

use gate::{RunLease, acceptance_ready, resolve_base};
use journal::Journal;
use select::{caps_a_run, ordered, repo_root, review_state, same_repo, schedule, skip_reason};
use stops::Stop;
use worker::{Ctx, Mode, Verdict, work};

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
    let mut command = if args.resume {
        Vec::new()
    } else {
        recipe::resolve(args, env)?
    };
    if args.tasks == 0 {
        return Err(MedhaError::Usage("--tasks needs at least 1".to_owned()));
    }
    let mut fallback = match args.budget.as_deref() {
        Some(spec) => parse_budget(spec).map_err(MedhaError::Usage)?,
        None => Budget::default(),
    };
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let file = find_project_in_vault(&vault, &args.project)?;
    let project_dir = dir_of(&file);
    if args.list_runs {
        return Journal::list(&project_dir);
    }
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
    let now = stamp(clock);
    let _lease = RunLease::take(&project_dir, &now)?;
    let mut args = args.clone();
    let fresh_base = if args.resume {
        None
    } else {
        Some(resolve_base(&repo, args.base.as_deref())?)
    };
    let journal = Journal::open(
        &project_dir,
        &repo,
        &args,
        &run_id(&now, env),
        fresh_base.as_ref().map_or("", |base| base.name.as_str()),
        &now,
        env,
    )?;
    let id = journal.id.as_str();
    let base = match fresh_base {
        Some(base) => base,
        None => {
            recipe::restore(&mut args, &journal)?;
            command = recipe::resolve(&args, env)?;
            args.tasks = journal.tasks;
            args.no_pr |= journal.no_pr;
            fallback = journal
                .budget
                .as_deref()
                .map(parse_budget)
                .transpose()
                .map_err(MedhaError::Usage)?
                .unwrap_or_default();
            resolve_base(&repo, Some(&journal.base))?
        }
    };
    let has_fallback = caps_a_run(&fallback);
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
        args: &args,
        clock,
        env,
        repo: &repo,
        run_id: id,
        journal: &journal,
        fallback,
        base: &base,
    };
    let stop_file = state_file(&project_dir, "stop");
    let mut report = journal.report.clone();
    let mut seen: Vec<_> = journal.workers.iter().map(|w| w.0.clone()).collect();
    let mut attempted = seen.len();
    let mut pending = journal.workers.iter();
    let (mut reviewed, mut blocked) = (0usize, 0usize);
    let stop = loop {
        if lock::is_interrupted() {
            break Stop::Interrupted;
        }
        if stop_file.exists() {
            break Stop::Halted;
        }
        let doc = Document::read_file(&file)?;
        let prior = pending.next();
        let (pick, mode) = if let Some(worker) = prior {
            let Some(recovered) = recovery::resume(&doc, &repo, worker, &mut report)? else {
                continue;
            };
            recovered
        } else {
            if attempted >= args.tasks {
                break Stop::Tasks(attempted);
            }
            let Some(pick) = ordered(&doc)
                .into_iter()
                .find(|pick| !seen.contains(&pick.slug))
            else {
                break Stop::Drained;
            };
            seen.push(pick.slug.clone());
            (pick, Mode::Fresh)
        };
        seen.push(pick.slug.clone());
        if !worktree::is_task_slug(&pick.slug) {
            match select::block_invalid(cli, &file, &project_dir, pick.slug, env) {
                Ok(line) => report.push_str(&line),
                Err(line) => stderr.push_str(&line),
            }
            continue;
        }
        if !matches!(mode, Mode::Verify)
            && let Some(why) = skip_reason(&pick, has_fallback)
        {
            rows.push((pick.slug.clone(), Verdict::Skipped(why.clone())));
            report.push_str(&format!("{}: {why}\n", pick.slug));
            continue;
        }
        let (in_review, cap) = review_state(&doc);
        if in_review >= cap {
            break Stop::ReviewCap { in_review, cap };
        }
        if !matches!(mode, Mode::Verify) && ctx.command.is_empty() {
            return Err(MedhaError::Refusal(format!(
                "{report}{}: supply the driver after -- to resume",
                pick.slug
            )));
        }
        let action = match mode {
            Mode::Fresh => None,
            Mode::Relaunch => Some("relaunched"),
            Mode::Verify => Some("continued at verify"),
        };
        let (verdict, warning) = work(&mut ctx, &pick, mode);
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
        if prior.is_none() {
            attempted += 1;
        }
        if let Some(action) = action {
            report.push_str(&format!("{}: {action}\n", pick.slug));
        }
        let phase = if name == "review" {
            "reviewed"
        } else {
            "blocked"
        };
        journal.phase(&pick.slug, phase, 0, "", &now, env)?;
        report.push_str(&format!("{}: {name} ({detail})\n", pick.slug));
        stderr.push_str(&record(
            cli,
            &project_dir,
            &now,
            (name, &pick.slug, &format!("run {id} · {detail}")),
            env,
        ));
    };
    let recoverable = matches!(stop, Stop::Interrupted | Stop::Stuck)
        || args.resume && matches!(stop, Stop::Halted | Stop::ReviewCap { .. });
    if !recoverable {
        journal.finish(&stamp(clock), env)?;
    }
    let mut out = stop.finish(report, reviewed, blocked);
    out.stderr = stderr;
    digest::finish(&ctx, &file, &journal.started, &rows, &mut out);
    Ok(out)
}
