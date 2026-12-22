use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::budget::Budget;
use crate::cli::{Cli, ExecArgs, ReviewArgs, RunArgs, StartArgs, VerifyArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::exit;
use crate::verbs::exec::{Launch, Spend};
use crate::verbs::{review, stamp, start, verify};
use crate::worktree::{self, Worktree};

use super::fault::{
    Early, Fail, block_task, broke, fail, interrupted_reason, interrupted_state, judged, said, tag,
};
use super::gate::Base;
use super::publish::publish;
use super::retry;
use super::select::{Pick, worktree_path};
use super::text::{substitute, unmeasured, write_brief};

#[derive(Clone)]
pub(super) struct Ctx<'a> {
    pub(super) quota: &'a super::quota::Gate<'a>,
    pub(super) goal: Option<super::goal::State>,
    pub(super) deadline: Option<chrono::NaiveDateTime>,
    pub(super) command: Vec<String>,
    pub(super) cli: &'a Cli,
    pub(super) args: &'a RunArgs,
    pub(super) clock: &'a (dyn Clock + Sync),
    pub(super) env: &'a (dyn Fn(&str) -> Option<OsString> + Sync),
    pub(super) repo: &'a Path,
    pub(super) journal: &'a super::journal::Journal,
    pub(super) run_id: &'a str,
    pub(super) fallback: Budget,
    pub(super) spend: Vec<Spend>,
    pub(super) base: &'a Base,
}

impl Ctx<'_> {
    pub(super) fn phase(
        &self,
        pick: &Pick,
        phase: &str,
        pgid: u32,
        sha: &str,
    ) -> Result<(), MedhaError> {
        self.journal
            .phase(&pick.slug, phase, pgid, sha, &stamp(self.clock), self.env)
    }
}

#[path = "worker_types.rs"]
mod types;
pub(super) use types::{Mode, Verdict};

struct Prepared {
    tree: Worktree,
    brief: Option<PathBuf>,
    unmeasured: Option<String>,
}

fn begin(
    ctx: &Ctx,
    pick: &Pick,
    tree: &Worktree,
    mode: Mode,
) -> Result<(PathBuf, Option<String>), Early> {
    let slug = pick.slug.as_str();
    let brief = write_brief(ctx, pick)?;
    let parallel = ctx.args.parallel.unwrap_or(1) > 1;
    let base = retry::step(parallel, || {
        worktree::git(&tree.path, &["rev-parse", "HEAD"])
    })
    .map_err(|err| Early::Skip(format!("worktree: {err}")))?;
    if mode == Mode::Fresh {
        retry::step(parallel, || ctx.phase(pick, "prepared", 0, &base))
            .map_err(broke("journal"))?;
    }
    let body = format!(
        "repo {} · branch {} · base {base} · checkout:{}",
        ctx.repo.display(),
        tree.branch,
        tree.path.display()
    );
    let args = StartArgs {
        first: Some(slug.to_owned()),
        second: None,
        third: None,
        project: Some(ctx.args.project.clone()),
        run: Some(body),
        override_wip: None,
        no_baseline: ctx.base.ci.then(|| "verify: ci".to_owned()),
        resume: mode == Mode::Relaunch,
        worktree: Some(worktree_path(ctx.repo, slug).display().to_string()),
        harness: ctx.args.harness.clone(),
        tier: None,
        escalate: None,
        ask: Vec::new(),
        answer: Vec::new(),
    };
    let started = retry::step(parallel, || start::run(ctx.cli, &args, ctx.clock, ctx.env));
    match started {
        Err(err) if err.code() == exit::REVIEW_CAP => Err(Early::NoSlot),
        Err(MedhaError::Interrupted(_)) => Err(Early::Interrupted),
        Err(err) => Err(Early::Skip(format!("start: {err}"))),
        Ok(out) if out.exit_code != 0 => Err(Early::Skip(format!("start: {}", said(&out)))),
        Ok(out) => Ok((brief, unmeasured(&out))),
    }
}

fn discard(ctx: &Ctx, tree: &Worktree) {
    if worktree::remove(ctx.repo, &tree.path).is_ok() {
        let _ = worktree::git(ctx.repo, &["branch", "-d", &tree.branch]);
    }
}

fn prepare(ctx: &Ctx, pick: &Pick, mode: Mode) -> Result<Prepared, Early> {
    for (slug, reason) in &ctx.journal.unsafe_drivers {
        if slug == &pick.slug {
            return Err(Early::Skip(reason.clone()));
        }
    }
    if mode == Mode::Relaunch
        && let Some(reason) = pick
            .attempt_refusal(&ctx.fallback, ctx.journal.launches(&pick.slug))
            .or_else(|| super::skip_reason(pick, super::caps_a_run(&ctx.fallback)))
    {
        return Err(Early::Skip(reason));
    }
    let base_dir = ctx.repo.join(".medha").join("wt");
    let parallel = ctx.args.parallel.unwrap_or(1) > 1;
    let tree = retry::step(parallel, || {
        retry::refs(ctx, || {
            worktree::create_for_run(ctx.repo, &base_dir, &pick.slug, &ctx.base.from, parallel)
        })
    })
    .map_err(|err| Early::Skip(format!("worktree: {err}")))?;
    if mode == Mode::Verify {
        return Ok(Prepared {
            tree,
            brief: super::goal_drive::resume_brief(ctx, pick)?,
            unmeasured: None,
        });
    }
    match begin(ctx, pick, &tree, mode) {
        Ok((brief, unmeasured)) => Ok(Prepared {
            tree,
            brief: Some(brief),
            unmeasured,
        }),
        Err(early) => {
            if tree.created {
                retry::refs(ctx, || discard(ctx, &tree));
            }
            Err(early)
        }
    }
}

fn drive(ctx: &mut Ctx, pick: &Pick, prepared: &Prepared) -> Result<String, Fail> {
    let (slug, project) = (pick.slug.as_str(), ctx.args.project.as_str());
    let tree = &prepared.tree;
    if let Some(brief) = &prepared.brief {
        ctx.phase(pick, "started", 0, "")
            .map_err(broke("journal"))?;
        if let Some(why) = &prepared.unmeasured {
            return Err(Fail::Task(why.clone()));
        }
        let model = ctx.args.model.as_deref().unwrap_or_default();
        let command = ctx
            .command
            .iter()
            .map(|arg| {
                if ctx.args.harness.is_some() {
                    crate::config::expand_argument(arg, slug, &tree.path, brief, model)
                        .ok_or_else(|| Fail::Task("unknown placeholder".to_owned()))
                } else {
                    Ok(substitute(arg, slug, &tree.path, brief))
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        let (journal, clock, env) = (ctx.journal, ctx.clock, ctx.env);
        let record = |pid| journal.phase(slug, "driver", pid, "", &stamp(clock), env);
        let launch = Launch {
            quota: ctx.args.quota.as_deref().unwrap_or_default(),
            direct: ctx.args.harness.is_some(),
            on_spawn: Some(&record),
            caps: ctx.fallback.clone(),
            dir: Some(tree.path.clone()),
            env: vec![
                ("MEDHA_RUN".to_owned(), ctx.run_id.to_owned()),
                ("MEDHA_TASK".to_owned(), slug.to_owned()),
                ("MEDHA_PROJECT".to_owned(), project.to_owned()),
            ],
        };
        let exec = ExecArgs {
            first: Some(slug.to_owned()),
            second: None,
            project: Some(project.to_owned()),
            optimizing: None,
            command,
        };
        if ctx.goal.is_some() {
            super::goal_drive::iterate(ctx, pick, brief, &exec, &launch)?;
        } else {
            let mut spend = Vec::new();
            let result = ctx.quota.launch(ctx, pick, &exec, &launch, &mut spend);
            ctx.spend.extend(spend);
            let (out, code) = result?;
            if out.exit_code != 0 {
                return Err(Fail::Task(format!("driver stopped: {}", said(&out))));
            }
            if code != 0 {
                return Err(Fail::Task(format!("driver exited {code}")));
            }
        }
    }
    ctx.phase(pick, "verify", 0, "").map_err(broke("journal"))?;
    judged(
        verify::for_run(
            ctx.base.ci,
            ctx.cli,
            &VerifyArgs {
                first: Some(slug.to_owned()),
                second: None,
                project: Some(project.to_owned()),
                dry_run: false,
            },
            ctx.clock,
            ctx.env,
        ),
        "verify",
    )?;

    let sha = worktree::git(&tree.path, &["rev-parse", "--short", "HEAD"]).map_err(fail("git"))?;
    let trace = super::goal_drive::trace(ctx, publish(ctx, pick, tree, &sha)?);
    let pushed =
        (!ctx.args.no_pr).then(|| format!("left behind: {trace} on branch {}", tree.branch));
    judged(
        review::run(
            ctx.cli,
            &ReviewArgs {
                first: Some(slug.to_owned()),
                second: None,
                project: Some(project.to_owned()),
                trace: Some(trace.clone()),
            },
            ctx.clock,
            ctx.env,
        ),
        "review",
    )
    .map_err(|failure| match &pushed {
        Some(note) => tag(failure, note),
        None => failure,
    })?;
    Ok(trace)
}

pub(super) fn work(ctx: &mut Ctx, pick: &Pick, mode: Mode) -> (Verdict, String) {
    let mut left_behind = (String::new(), std::path::PathBuf::new());
    let result = match prepare(ctx, pick, mode) {
        Ok(prepared) => {
            left_behind = (prepared.tree.branch.clone(), prepared.tree.path.clone());
            drive(ctx, pick, &prepared)
        }
        Err(Early::Skip(why)) if mode != Mode::Fresh => Err(Fail::Task(why)),
        Err(Early::NoSlot) => return (Verdict::NoSlot, String::new()),
        Err(Early::Skip(why)) => return (Verdict::Skipped(why), String::new()),
        Err(Early::Interrupted) => {
            let state = "not started; the task is untouched".to_owned();
            return (Verdict::Interrupted(state), String::new());
        }
    };
    match result {
        Err(Fail::Task(why)) if super::goal_drive::missing_driver(ctx) => {
            (Verdict::Skipped(why), String::new())
        }
        Ok(trace) => (Verdict::Review(trace), String::new()),
        Err(Fail::Paused(stop)) => (Verdict::Paused(stop), String::new()),
        Err(Fail::Interrupted(note)) => {
            let reason = interrupted_reason(note, &left_behind);
            let state = interrupted_state(block_task(ctx, pick, &reason), &reason);
            (Verdict::Interrupted(state), String::new())
        }
        Err(Fail::Task(reason)) => match block_task(ctx, pick, &reason) {
            Ok(()) => (Verdict::Blocked(reason), String::new()),
            Err(err) => {
                let warning = format!("could not block {}: {err}\n", pick.slug);
                (
                    Verdict::Stuck(format!(
                        "still in-progress: could not block it ({err}); {reason}"
                    )),
                    warning,
                )
            }
        },
    }
}
