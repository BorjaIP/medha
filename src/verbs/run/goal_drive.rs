use std::path::{Path, PathBuf};

use crate::budget::usd;
use crate::cli::ExecArgs;
use crate::paths::state_file;
use crate::verbs::exec::{Launch, Spend};
use crate::verbs::r#loop::GoalRound;
use crate::verbs::stamp;
use crate::{exit, lock};

use super::fault::{Fail, broke, said};
use super::goal::{self, Row, State};
use super::select::Pick;
use super::text::write_brief;
use super::worker::Ctx;

const MISSING_DRIVER: &str = "missing-driver";

pub(super) fn missing_driver(ctx: &Ctx) -> bool {
    ctx.goal
        .as_ref()
        .is_some_and(|g| g.reason == MISSING_DRIVER)
}

pub(super) fn resume_brief(ctx: &Ctx, pick: &Pick) -> Result<Option<PathBuf>, Fail> {
    ctx.goal
        .as_ref()
        .map(|_| write_brief(ctx, pick))
        .transpose()
}

pub(super) fn trace(ctx: &Ctx, mut trace: String) -> String {
    if let Some(goal) = &ctx.goal {
        trace.push_str(&format!(" · stop: {}", goal.reason));
    }
    trace
}

fn usage(spend: &Spend) -> String {
    let count = |n: Option<u64>| n.map_or_else(|| "unknown".to_owned(), |v| v.to_string());
    let cost = spend.cents.map_or_else(
        || "unknown usd".to_owned(),
        |v| format!("${}", usd::amount(v)),
    );
    format!(
        "{} tokens, {} calls, {}s, {cost}",
        count(spend.tokens),
        count(spend.calls),
        spend.seconds
    )
}

fn state<'a>(ctx: &'a mut Ctx<'_>) -> Result<&'a mut State, Fail> {
    ctx.goal
        .as_mut()
        .ok_or_else(|| Fail::Task("The goal is not defined".into()))
}

fn check(ctx: &mut Ctx, round: &GoalRound) -> Result<bool, Fail> {
    if lock::is_interrupted() {
        return Err(Fail::Interrupted(None));
    }
    let (clock, env, deadline) = (ctx.clock, ctx.env, ctx.deadline);
    let goal = state(ctx)?;
    let stop = round
        .check(&stamp(clock), &mut goal.warnings, env)
        .map_err(broke("loop check"))?;
    if lock::is_interrupted() {
        return Err(Fail::Interrupted(None));
    }
    if let [.., prev, last] = goal.rows.as_slice()
        && prev.outcome == "failed"
        && last.outcome == "failed"
    {
        goal.reason = "driver-failures".into();
        goal.code = exit::REFUSAL;
        return Err(Fail::Task("Two consecutive driver failures".into()));
    }
    (goal.reason, goal.code) = if let Some(stop) = stop {
        stop
    } else if state_file(&goal.dir, "stop").exists() {
        ("stop-file".into(), exit::OK)
    } else if deadline.is_some_and(|end| clock.now() >= end) {
        ("window".into(), exit::OK)
    } else if goal.rows.len() >= goal.limit {
        ("iterations".into(), exit::RUN_ITERATIONS)
    } else {
        return Ok(false);
    };
    Ok(true)
}

fn finish_iteration(ctx: &mut Ctx, round: &GoalRound, mut row: Row) -> Result<(), Fail> {
    if row.kpi.is_empty() {
        let (cli, clock, env) = (ctx.cli, ctx.clock, ctx.env);
        row.kpi = round
            .record(cli, &stamp(clock), env, &mut state(ctx)?.warnings)
            .map_err(broke("iter-end"))?;
    }
    goal::checkpoint(ctx, row)
}

pub(super) fn iterate(
    ctx: &mut Ctx,
    pick: &Pick,
    brief: &Path,
    exec: &ExecArgs,
    launch: &Launch,
) -> Result<(), Fail> {
    let (cli, clock, env) = (ctx.cli, ctx.clock, ctx.env);
    let tree = launch
        .dir
        .as_deref()
        .ok_or_else(|| Fail::Task("The worktree is missing".into()))?;
    let goal = state(ctx)?;
    let mut round = GoalRound::load(&goal.dir, tree).map_err(broke("loop.md"))?;
    round
        .open(cli, &stamp(clock), env, &mut goal.warnings)
        .map_err(broke("round-start"))?;
    if let Some(row) = goal::pending(ctx, &round)? {
        finish_iteration(ctx, &round, row)?;
    }
    let mut launches = ctx.journal.launches(&pick.slug);
    while !check(ctx, &round)? {
        if exec.command.is_empty() {
            let goal = state(ctx)?;
            goal.reason = MISSING_DRIVER.into();
            goal.code = exit::REFUSAL;
            return Err(Fail::Task("Pass the driver after -- to resume".into()));
        }
        if let Some(reason) = pick.attempt_refusal(&ctx.fallback, launches) {
            return Err(Fail::Task(reason));
        }
        goal::brief(ctx, pick, brief, &round)?;
        let mut attempts = Vec::new();
        let result = ctx
            .quota
            .launch(ctx, pick, exec, launch, brief, &mut attempts);
        let spend = attempts.last().filter(|s| !s.quota).map(usage);
        ctx.spend.extend(attempts);
        let (out, code) = result?;
        if let Some(spend) = spend {
            let outcome = if code == 0 && out.exit_code == 0 {
                "ok"
            } else {
                "failed"
            };
            let row = Row {
                n: state(ctx)?.rows.len() + 1,
                kpi: String::new(),
                outcome: outcome.to_owned(),
                spend,
            };
            if out.exit_code == 0 {
                goal::stage(ctx, &round, &row)?;
            }
            finish_iteration(ctx, &round, row)?;
            launches += 1;
        }
        if out.exit_code != 0 {
            return Err(Fail::Task(format!("driver stopped: {}", said(&out))));
        }
    }
    Ok(())
}
