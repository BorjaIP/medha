use std::path::{Path, PathBuf};

use crate::cli::NoteArgs;
use crate::lock::{self, LockOptions};
use crate::verbs::{commit, note, read_snapshot};

use super::{Ctx, Fail, GoalRound, MedhaError, Pick, State, broke, fail, stamp};

impl State {
    fn path(&self) -> PathBuf {
        self.dir
            .join("notes")
            .join(format!("goal-{}.md", self.slug))
    }
}

fn write(ctx: &Ctx, heading: Option<String>, body: String) -> Result<(), MedhaError> {
    let state = ctx.goal.as_ref().ok_or_else(super::missing)?;
    let args = NoteArgs {
        project: ctx.args.project.clone(),
        topic: format!("goal-{}", state.slug),
        title: Some(format!("Goal: {}", state.slug)),
        body: Some(body),
        body_file: None,
        stdin: false,
        append: heading.is_some(),
        heading,
        link_task: None,
    };
    note::run(ctx.cli, &args, ctx.clock, ctx.env).map(|_| ())
}

pub(super) fn init(ctx: &Ctx, job: &Pick, stop: &str) -> Result<(), MedhaError> {
    let state = ctx.goal.as_ref().ok_or_else(super::missing)?;
    if !state.path().exists() {
        let body = format!(
            "{}\n\nStop: {stop}\n\nAcceptance: {}",
            state.text, job.acceptance
        );
        write(ctx, None, body)?;
    }
    complete(ctx)
}

fn marker(ctx: &Ctx, n: usize) -> String {
    format!("## Iteration {n} · {} · pending", ctx.run_id)
}

pub(in crate::verbs::run) fn brief(
    ctx: &Ctx,
    pick: &Pick,
    path: &Path,
    round: &GoalRound,
) -> Result<(), Fail> {
    let state = ctx
        .goal
        .as_ref()
        .ok_or_else(super::missing)
        .map_err(broke("goal"))?;
    let n = state.rows.len() + 1;
    let now = stamp(ctx.clock);
    let remaining = round.remaining(&now).map_err(broke("budget"))?;
    let note = state.path();
    let pending = marker(ctx, n);
    if !std::fs::read_to_string(&note)
        .map_err(fail("note"))?
        .contains(&pending)
    {
        write(ctx, Some(pending[3..].into()), format!("Started: {now}")).map_err(broke("note"))?;
    }
    let text = format!(
        "# Goal: {}\n\nIteration: {n} of {}\nProject: {}\nTask: {}\nStop: {}\nRemaining round budget: {remaining}\n\n## Acceptance\n\n{}\n\nState note: {}\n\nRead the note first. Commit your changes on task/{}. Append Did, Learned and Next to the current iteration in the note. File new work only with medha add --discovered-by {}. Do not close the task.\n",
        state.text,
        state.limit,
        ctx.args.project,
        pick.slug,
        round.stop,
        pick.acceptance,
        note.display(),
        pick.slug,
        pick.slug
    );
    std::fs::write(path, text).map_err(fail("brief"))
}

pub(super) fn complete(ctx: &Ctx) -> Result<(), MedhaError> {
    let state = ctx.goal.as_ref().ok_or_else(super::missing)?;
    let Some(row) = state.rows.last() else {
        return Ok(());
    };
    let options = LockOptions::from_env(ctx.env, ctx.cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&state.dir, &options, ctx.env)?;
    let path = state.path();
    let before = read_snapshot(&path)?;
    let text = std::str::from_utf8(&before).map_err(|e| MedhaError::Failure(e.to_string()))?;
    let pending = marker(ctx, row.n);
    if let Some(at) = text.rfind(&pending) {
        let header = format!(
            "## Iteration {} · {} · kpi {} · {}",
            row.n,
            stamp(ctx.clock),
            row.kpi,
            row.spend
        );
        let mut after = text.to_owned();
        after.replace_range(at..at + pending.len(), &header);
        commit(&path, after.as_bytes(), Some(&before))?;
    }
    Ok(())
}

impl State {
    pub fn digest(&self) -> String {
        let goal: String = self.text.chars().take(200).collect();
        let mut body =
            format!("\n## Goal\n\n{goal}\n\n| n | KPI | Outcome | Spend |\n|---|---|---|---|\n");
        for row in &self.rows {
            body.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                row.n, row.kpi, row.outcome, row.spend
            ));
        }
        let reached = if self.reason == "goal" { "yes" } else { "no" };
        body.push_str(&format!("\nStop: {}\n\nReached: {reached}\n", self.reason));
        body
    }
}
