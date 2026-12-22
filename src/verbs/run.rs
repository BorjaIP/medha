use crate::budget::{Budget, parse_budget};
use crate::cli::{Cli, RunArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::lock::{self, LockOptions};
use crate::paths::state_file;
use crate::verbs::log::month_of;
use crate::verbs::{VerbOutput, dir_of, find_project_in_vault, queue, run_dir, stamp};
use crate::worktree;

mod admit;
mod digest;
mod events;
mod failures;
mod fault;
mod gate;
mod goal;
mod goal_drive;
mod journal;
mod orphan;
mod pool;
mod preset;
mod publish;
mod quota;
mod recipe;
mod recovery;
mod refusal;
mod reservation;
mod retry;
mod round;
mod select;
mod stops;
mod text;
mod touch;
mod worker;

use events::record;
use gate::{RunLease, acceptance_ready, resolve_base, run_base, work};
use journal::Journal;
pub(super) use journal::agents::report as agents;
pub use refusal::run;
use select::{caps_a_run, ordered, repo_root, review_state, same_repo, schedule, skip_reason};
use stops::Stop;
use worker::{Ctx, Mode, Verdict};

const USAGE: &str = "usage: medha run --project P [--goal SLUG [--iterations N] | --preset night] [--until HH:MM] [--tasks N] [--parallel N] [--budget SPEC] [--base BRANCH] [--no-pr] [--no-digest] [--dry-run] [--harness LABEL [--model ID] | -- <command...>]";

fn execute(
    cli: &Cli,
    mut args: RunArgs,
    clock: &(dyn Clock + Sync),
    env: &(dyn Fn(&str) -> Option<std::ffi::OsString> + Sync),
    report_refusal: &mut bool,
) -> Result<VerbOutput, MedhaError> {
    if args.tasks == Some(0) {
        return Err(MedhaError::Usage("--tasks needs at least 1".to_owned()));
    }
    let budget = |spec: Option<&str>| match spec {
        Some(spec) => parse_budget(spec).map_err(MedhaError::Usage),
        None => Ok(Budget::default()),
    };
    let mut fallback = budget(args.budget.as_deref())?;
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let file = find_project_in_vault(&vault, &args.project)?;
    let project_dir = dir_of(&file);
    if args.list_runs || args.abandon.is_some() {
        return Journal::manage(&project_dir, args.abandon.as_deref(), &stamp(clock), env);
    }
    *report_refusal = !args.no_digest && !args.dry_run;
    let mut deadline = preset::apply(&mut args, &project_dir, clock)?;
    let mut commands = if args.resume {
        (Vec::new(), Vec::new())
    } else {
        recipe::resolve(&mut args, env)?
    };
    let repo = repo_root()?;
    let doc = Document::read_file(&file)?;
    if !same_repo(&repo, &run_dir(&project_dir, &doc)) {
        return Err(MedhaError::Usage(format!(
            "the repo: of {} does not name the repository of this directory ({})",
            file.display(),
            repo.display()
        )));
    }
    if let Some(plan) = goal::preflight(&args, &doc, &project_dir, &repo, &fallback)? {
        return Ok(plan);
    }
    let ci = acceptance_ready(&project_dir)?;
    let preflight = super::preflight::check(cli, clock, env, Some(&repo), ci)?;
    if preflight.exit_code != 0 {
        return Ok(preflight);
    }
    let (max_fails, task_wall) = crate::verbs::r#loop::run_limits(&project_dir)?;
    let now = stamp(clock);
    let _lease = RunLease::take(&project_dir, &now)?;
    let fresh_base = if args.resume {
        None
    } else {
        Some(run_base(&repo, args.base.as_deref(), ci, args.no_pr)?)
    };
    let journal = Journal::open(
        &project_dir,
        &repo,
        &args,
        &recipe::run_id(&now, env),
        fresh_base.as_ref().map_or("", |base| base.name.as_str()),
        &now,
        env,
    )?;
    let id = journal.id.as_str();
    let base = match fresh_base {
        Some(base) => base,
        None => {
            *report_refusal &= !journal.no_digest;
            recipe::restore(&mut args, &journal)?;
            if args.preset.is_none() && journal.preset.is_some() {
                args.preset.clone_from(&journal.preset);
                deadline = preset::apply(&mut args, &project_dir, clock)?;
            }
            commands = recipe::resolve(&mut args, env)?;
            args.parallel = args.parallel.or(journal.parallel);
            args.no_pr |= journal.no_pr;
            fallback = budget(journal.budget.as_deref())?;
            run_base(&repo, Some(&journal.base), ci, args.no_pr)?
        }
    };
    let merged = queue::reconcile(cli, &vault, &args.project, clock, env)?;
    *report_refusal = false;
    let mut stderr = merged.stdout + &merged.stderr;
    stderr.push_str(&events::started(cli, &project_dir, &now, &journal, env));
    let mut rows = Vec::new();
    let mut ctx = Ctx {
        quota: &quota::Gate::new(&args, &project_dir, env, commands.1),
        goal: None,
        deadline,
        task_wall: select::task_wall(task_wall),
        spend: Vec::new(),
        command: commands.0,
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
    if let Some(spec) = &journal.goal {
        return goal::run(&mut ctx, &file, spec, stderr);
    }
    if args.parallel.unwrap_or(1) > 1 {
        return pool::run(&mut ctx, &file, stderr, max_fails);
    }
    let mut round = round::Round::new(&ctx, &project_dir)?;
    let mut report = journal.report.clone();
    let mut seen: Vec<_> = journal.workers.iter().map(|w| w.0.clone()).collect();
    let mut attempted = seen.len();
    let mut pending = journal.workers.iter();
    let mut failures = journal.failures;
    let (mut reviewed, mut blocked) = (0usize, 0usize);
    let stop = loop {
        if pending.len() == 0
            && let Some(stop) = failures.stop(max_fails)
        {
            break stop;
        }
        if lock::is_interrupted() {
            break Stop::Interrupted;
        }
        if state_file(&project_dir, "stop").exists() {
            break Stop::Halted;
        }
        if deadline.is_some_and(|end| clock.now() >= end) {
            break Stop::Window;
        }
        let doc = Document::read_file(&file)?;
        let prior = pending.next();
        let (pick, mode) = if let Some(worker) = prior {
            let Some(recovered) = recovery::resume(&doc, &repo, worker, &mut report)? else {
                continue;
            };
            recovered
        } else {
            if attempted >= journal.tasks {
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
        if mode == Mode::Fresh
            && let Some(why) = skip_reason(&pick, caps_a_run(&ctx.fallback))
        {
            rows.push((pick.slug.clone(), Verdict::Skipped(why.clone())));
            report.push_str(&format!("{}: {why}\n", pick.slug));
            continue;
        }
        let (in_review, cap) = review_state(&doc);
        if in_review >= cap {
            break Stop::ReviewCap { in_review, cap };
        }
        if let Some(stop) = round.before(&mut stderr)? {
            break stop;
        }
        if !matches!(mode, Mode::Verify)
            && let Some(stop) = reservation::single(&ctx, &project_dir, &pick)?
        {
            break stop;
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
            Verdict::Paused(stop) => {
                report.push_str(&format!("{}: in-progress (quota)\n", pick.slug));
                break stop;
            }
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
        let phase = if name == "review" { "reviewed" } else { name };
        journal.phase(&pick.slug, phase, 0, "", &now, env)?;
        failures.record(phase);
        round.completed();
        report.push_str(&format!("{}: {name} ({detail})\n", pick.slug));
        stderr.push_str(&record(
            cli,
            &project_dir,
            &now,
            (name, &pick.slug, &format!("run {id} · {detail}")),
            env,
        ));
    };
    round.finish(&mut stderr)?;
    if !stop.recoverable(args.resume || ctx.quota.stopped()) {
        journal.finish(&stamp(clock), env, cli.wait.as_deref())?;
    }
    let mut out = stop.finish(report, reviewed, blocked);
    out.stderr = stderr;
    digest::finish(&ctx, &file, &journal.started, &rows, &mut out);
    Ok(out)
}
