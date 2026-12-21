use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::clock::{FixedClock, parse_stamp};
use crate::exit;
use crate::verbs::r#loop::GoalRound;
use crate::verbs::{collapse, field_of, waiting_on};

use super::fault::{Fail, broke, fail};
use super::select::{Pick, pick, worktree_path};
use super::{
    Budget, Ctx, Document, MedhaError, Mode, RunArgs, VerbOutput, Verdict, caps_a_run, digest,
    dir_of, preset, record, recovery, schedule, skip_reason, stamp, work,
};

#[path = "goal_note.rs"]
mod note;
pub(super) use note::brief;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Row {
    pub n: usize,
    pub kpi: String,
    pub outcome: String,
    pub spend: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Spec {
    pub(super) slug: String,
    limit: usize,
    until: Option<String>,
    #[serde(skip)]
    rows: Vec<Row>,
    #[serde(skip)]
    pending: Option<((u64, usize), Row)>,
}

impl Spec {
    pub fn new(args: &RunArgs) -> Option<Self> {
        Some(Self {
            slug: args.goal.clone()?,
            limit: usize::from(args.iterations.unwrap_or(10)),
            until: args.until.clone(),
            rows: Vec::new(),
            pending: None,
        })
    }

    pub fn restore(&mut self, line: &str) -> Option<()> {
        if let Some(json) = line.strip_prefix("pending ") {
            let (position, row): ((u64, usize), Row) = serde_json::from_str(json).ok()?;
            if self.pending.is_some() || row.n != self.rows.len() + 1 || row.n > self.limit {
                return None;
            }
            self.pending = Some((position, row));
            return Some(());
        }
        let row: Row = serde_json::from_str(line).ok()?;
        if row.n != self.rows.len() + 1 || row.n > self.limit {
            return None;
        }
        self.pending = None;
        self.rows.push(row);
        Some(())
    }
}

#[derive(Clone)]
pub(super) struct State {
    pub dir: PathBuf,
    pub limit: usize,
    pub rows: Vec<Row>,
    pub reason: String,
    pub code: i32,
    pub warnings: String,
    text: String,
    slug: String,
}

pub(super) fn validate_resume(args: &RunArgs, spec: Option<&Spec>) -> Result<(), MedhaError> {
    if args
        .goal
        .as_ref()
        .is_some_and(|s| Some(s) != spec.map(|g| &g.slug))
        || spec.is_some_and(|g| {
            !(1..=100).contains(&g.limit)
                || args.parallel.unwrap_or(1) > 1
                || args.tasks.is_some()
                || args.preset.is_some()
                || args.iterations.is_some_and(|n| usize::from(n) != g.limit)
        })
    {
        return Err(MedhaError::Usage(
            "The options do not match the interrupted goal run".into(),
        ));
    }
    Ok(())
}

fn select(doc: &Document, slug: &str, fallback: &Budget, resume: bool) -> Result<Pick, MedhaError> {
    let task = doc.require_task(slug)?;
    if field_of(task, "owner") != "agent"
        || field_of(task, "mode") != "goal"
        || task.fields("mode").count() != 1
        || !waiting_on(doc, task).is_empty()
        || !(task.status() == Some("backlog") || resume && task.status() == Some("in-progress"))
    {
        return Err(MedhaError::Refusal(format!(
            "{slug}: --goal needs an available task with owner::agent and mode::goal"
        )));
    }
    let job = pick(doc, task);
    if let Some(reason) = skip_reason(&job, caps_a_run(fallback)) {
        return Err(MedhaError::Refusal(format!("{slug}: {reason}")));
    }
    Ok(job)
}

pub(super) fn preflight(
    args: &RunArgs,
    doc: &Document,
    dir: &Path,
    repo: &Path,
    fallback: &Budget,
) -> Result<Option<VerbOutput>, MedhaError> {
    if args.resume {
        return Ok(None);
    }
    let plan = if let Some(slug) = &args.goal {
        select(doc, slug, fallback, false)?;
        let tree = worktree_path(repo, slug);
        GoalRound::load(dir, &tree)?;
        format!(
            "{slug} -> {} · {} iteraciones\n",
            tree.display(),
            args.iterations.unwrap_or(10)
        )
    } else if args.dry_run {
        schedule(
            doc,
            &args.project,
            repo,
            caps_a_run(fallback),
            args.tasks.unwrap_or(1),
        )
    } else {
        return Ok(None);
    };
    Ok(args.dry_run.then(|| VerbOutput::new(plan, String::new())))
}

fn missing() -> MedhaError {
    MedhaError::Failure("The goal state is missing".into())
}

pub(super) fn stage(ctx: &Ctx, round: &GoalRound, row: &Row) -> Result<(), Fail> {
    let pos = round.position().map_err(broke("loop"))?;
    let json = serde_json::to_string(&(pos, row)).map_err(fail("journal"))?;
    ctx.journal
        .append(&format!("**Iteration:** pending {json}\n"), ctx.env, false)
        .map_err(broke("journal"))
}

pub(super) fn pending(ctx: &Ctx, round: &GoalRound) -> Result<Option<Row>, Fail> {
    let Some((pos, row)) = ctx
        .journal
        .goal
        .as_ref()
        .and_then(|spec| spec.pending.as_ref())
    else {
        return Ok(None);
    };
    let mut row = row.clone();
    row.kpi = round.recover(*pos).map_err(broke("loop"))?;
    Ok(Some(row))
}

pub(super) fn checkpoint(ctx: &mut Ctx, row: Row) -> Result<(), Fail> {
    let json = serde_json::to_string(&row).map_err(fail("journal"))?;
    ctx.journal
        .append(&format!("**Iteration:** {json}\n"), ctx.env, false)
        .map_err(broke("journal"))?;
    let state = ctx
        .goal
        .as_mut()
        .ok_or_else(missing)
        .map_err(broke("goal"))?;
    state.rows.push(row);
    note::complete(ctx).map_err(broke("note"))
}

pub(super) fn run(
    ctx: &mut Ctx,
    file: &Path,
    spec: &Spec,
    mut stderr: String,
) -> Result<VerbOutput, MedhaError> {
    let dir = dir_of(file);
    let doc = Document::read_file(file)?;
    let slug = &spec.slug;
    let mut report = ctx.journal.report.clone();
    let job = select(&doc, slug, &ctx.fallback, !ctx.journal.workers.is_empty())?;
    let mut mode = Mode::Fresh;
    if let Some(worker) = ctx.journal.workers.first() {
        if worker.0 != *slug || ctx.journal.workers.len() != 1 {
            return Err(MedhaError::Refusal("Inconsistent goal journal".into()));
        }
        let Some((_, recovered)) = recovery::resume(&doc, ctx.repo, worker, &mut report)? else {
            return Err(MedhaError::Refusal(report));
        };
        if recovered != Mode::Fresh {
            mode = Mode::Verify;
        }
    }
    if ctx.args.resume && spec.until.is_some() && ctx.args.until.is_none() {
        let mut args = ctx.args.clone();
        args.until.clone_from(&spec.until);
        let start = FixedClock(parse_stamp(&ctx.journal.started, "journal")?);
        ctx.deadline = preset::apply(&mut args, &dir, &start)?;
    }
    let round = GoalRound::load(&dir, &worktree_path(ctx.repo, slug))?;
    ctx.goal = Some(State {
        dir: dir.clone(),
        limit: spec.limit,
        rows: spec.rows.clone(),
        reason: String::new(),
        code: exit::REFUSAL,
        warnings: String::new(),
        text: collapse(&format!("{} {}", job.title, job.description)),
        slug: slug.clone(),
    });
    note::init(ctx, &job, &round.stop)?;
    let (verdict, warning) = work(ctx, &job, mode);
    stderr.push_str(&warning);
    let finish = |ctx: &Ctx, verdict, mut out| {
        let rows = [(slug.clone(), verdict)];
        digest::finish(ctx, file, &ctx.journal.started, &rows, &mut out);
        Ok(out)
    };
    let state = ctx.goal.as_mut().ok_or_else(missing)?;
    stderr.push_str(&state.warnings);
    let rejected = state.reason == "goal" && !matches!(verdict, Verdict::Review(_));
    let (name, detail) = match &verdict {
        Verdict::Paused(stop) => {
            state.reason = stop.pause_reason().into();
            report.push_str(&format!("{slug}: in-progress (quota)\n"));
            let mut out = stop.finish(report, 0, 0);
            out.stderr = stderr;
            return finish(ctx, verdict, out);
        }
        Verdict::Review(trace) => ("review", trace),
        Verdict::Blocked(reason) => ("blocked", reason),
        Verdict::Skipped(reason) => ("skipped", reason),
        Verdict::Interrupted(detail) => {
            state.code = exit::INTERRUPTED;
            state.reason = "interrupted".into();
            ("interrupted", detail)
        }
        Verdict::Stuck(reason) => {
            state.code = exit::FAILURE;
            ("block-failed", reason)
        }
        Verdict::NoSlot => {
            state.code = exit::RUN_REVIEW_CAP;
            ("review-cap", slug)
        }
    };
    if rejected {
        (state.reason, state.code) = ("blocked".into(), exit::REFUSAL);
    } else if state.reason.is_empty() {
        state.reason = name.into();
    }
    let now = stamp(ctx.clock);
    if matches!(name, "review" | "blocked") {
        let phase = if name == "review" {
            "reviewed"
        } else {
            "blocked"
        };
        ctx.journal.phase(slug, phase, 0, "", &now, ctx.env)?;
        let event = format!("run {} · {detail}", ctx.run_id);
        stderr.push_str(&record(ctx.cli, &dir, &now, (name, slug, &event), ctx.env));
    }
    if !matches!(name, "interrupted" | "block-failed") && state.reason != "missing-driver" {
        ctx.journal.finish(&now, ctx.env, ctx.cli.wait.as_deref())?;
    }
    report.push_str(&format!(
        "{slug}: {name} ({detail})\nstop: {}\n",
        state.reason
    ));
    let out = VerbOutput {
        stdout: report,
        stderr,
        exit_code: u8::try_from(state.code).unwrap_or(1),
    };
    finish(ctx, verdict, out)
}
