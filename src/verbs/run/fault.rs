use super::{select::Pick, worker::Ctx};
use crate::cli::BlockArgs;
use crate::verbs::block;
use std::fmt::Display;

use crate::error::MedhaError;
use crate::verbs::VerbOutput;

pub(super) enum Fail {
    Task(String),
    Paused(super::Stop),
    Interrupted(Option<String>),
}

pub(super) enum Early {
    NoSlot,
    Skip(String),
    Interrupted,
}

impl From<Fail> for Early {
    fn from(fail: Fail) -> Self {
        match fail {
            Fail::Task(reason) => Early::Skip(reason),
            Fail::Interrupted(_) | Fail::Paused(_) => Early::Interrupted,
        }
    }
}

pub(super) fn fail<E: Display>(what: &str) -> impl FnOnce(E) -> Fail + '_ {
    move |err| Fail::Task(format!("{what}: {err}"))
}

pub(super) fn broke(what: &str) -> impl FnOnce(MedhaError) -> Fail + '_ {
    move |err| match err {
        MedhaError::Interrupted(_) => Fail::Interrupted(None),
        other => Fail::Task(format!("{what}: {other}")),
    }
}

pub(super) fn tag(failure: Fail, extra: &str) -> Fail {
    match failure {
        Fail::Task(reason) => Fail::Task(format!("{reason} · {extra}")),
        Fail::Interrupted(_) => Fail::Interrupted(Some(extra.to_owned())),
        other => other,
    }
}

pub(super) fn said(out: &VerbOutput) -> String {
    let text = if out.stderr.trim().is_empty() {
        &out.stdout
    } else {
        &out.stderr
    };
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(|| format!("exit {}", out.exit_code), str::to_owned)
}

pub(super) fn judged(
    result: Result<VerbOutput, MedhaError>,
    what: &str,
) -> Result<VerbOutput, Fail> {
    let out = result.map_err(broke(what))?;
    if out.exit_code == 0 {
        Ok(out)
    } else {
        Err(Fail::Task(format!("{what}: {}", said(&out))))
    }
}

pub(super) fn block_task(ctx: &Ctx, pick: &Pick, reason: &str) -> Result<(), MedhaError> {
    block::run_with(
        ctx.cli,
        &BlockArgs {
            first: Some(pick.slug.clone()),
            second: None,
            project: Some(ctx.args.project.clone()),
            reason: Some(reason.to_owned()),
            force: false,
        },
        ctx.env,
        ctx.args.parallel.unwrap_or(1) > 1,
    )
    .map(|_| ())
}

pub(super) fn interrupted_reason(
    note: Option<String>,
    left_behind: &(String, std::path::PathBuf),
) -> String {
    let (branch, path) = left_behind;
    let leftover = note.unwrap_or_else(|| format!("left behind: branch {branch}"));
    format!("interrupted · {leftover} · worktree {}", path.display())
}

pub(super) fn interrupted_state(
    blocked: Result<(), impl std::fmt::Display>,
    reason: &str,
) -> String {
    match blocked {
        Ok(()) => format!("blocked: {reason}"),
        Err(err) => format!("still in-progress: could not block it ({err}); {reason}"),
    }
}
