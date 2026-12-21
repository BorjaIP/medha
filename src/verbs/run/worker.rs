use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::budget::Budget;
use crate::cli::{BlockArgs, Cli, ExecArgs, ReviewArgs, RunArgs, StartArgs, VerifyArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::exit;
use crate::verbs::exec::{Launch, Spend, run_with};
use crate::verbs::{block, pr, review, start, verify};
use crate::worktree::{self, Worktree};

use super::fault::{Early, Fail, broke, fail, judged, said, tag};
use super::gate::Base;
use super::select::{Pick, worktree_path};
use super::text::{pr_args, substitute, unmeasured, write_brief};

pub(super) struct Ctx<'a> {
    pub(super) command: Vec<String>,
    pub(super) cli: &'a Cli,
    pub(super) args: &'a RunArgs,
    pub(super) clock: &'a dyn Clock,
    pub(super) env: &'a dyn Fn(&str) -> Option<OsString>,
    pub(super) repo: &'a Path,
    pub(super) run_id: &'a str,
    pub(super) fallback: Budget,
    pub(super) spend: Vec<Spend>,
    pub(super) base: &'a Base,
}

#[derive(Clone)]
pub(super) enum Verdict {
    Review(String),
    Blocked(String),
    Skipped(String),
    Interrupted(String),
    Stuck(String),
    NoSlot,
}

struct Prepared {
    tree: Worktree,
    brief: PathBuf,
    unmeasured: Option<String>,
}

fn begin(ctx: &Ctx, pick: &Pick, tree: &Worktree) -> Result<(PathBuf, Option<String>), Early> {
    let slug = pick.slug.as_str();
    let brief = write_brief(ctx, pick)?;
    let base = worktree::git(&tree.path, &["rev-parse", "HEAD"])
        .map_err(|err| Early::Skip(format!("worktree: {err}")))?;
    let body = format!(
        "repo {} · branch {} · base {base} · checkout:{}",
        ctx.repo.display(),
        tree.branch,
        tree.path.display()
    );
    let started = start::run(
        ctx.cli,
        &StartArgs {
            first: Some(slug.to_owned()),
            second: None,
            third: None,
            project: Some(ctx.args.project.clone()),
            run: Some(body),
            override_wip: None,
            no_baseline: None,
            resume: false,
            worktree: Some(worktree_path(ctx.repo, slug).display().to_string()),
            harness: ctx.args.harness.clone(),
            tier: None,
            escalate: None,
            ask: Vec::new(),
            answer: Vec::new(),
        },
        ctx.clock,
        ctx.env,
    );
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

fn prepare(ctx: &Ctx, pick: &Pick) -> Result<Prepared, Early> {
    let base_dir = ctx.repo.join(".medha").join("wt");
    let tree = worktree::create(ctx.repo, &base_dir, &pick.slug, &ctx.base.from)
        .map_err(|err| Early::Skip(format!("worktree: {err}")))?;
    match begin(ctx, pick, &tree) {
        Ok((brief, unmeasured)) => Ok(Prepared {
            tree,
            brief,
            unmeasured,
        }),
        Err(early) => {
            if tree.created {
                discard(ctx, &tree);
            }
            Err(early)
        }
    }
}

fn drive(ctx: &mut Ctx, pick: &Pick, prepared: &Prepared) -> Result<String, Fail> {
    let slug = pick.slug.as_str();
    let project = ctx.args.project.as_str();
    let tree = &prepared.tree;
    if let Some(why) = &prepared.unmeasured {
        return Err(Fail::Task(why.clone()));
    }
    let model = ctx.args.model.as_deref().unwrap_or_default();
    let command = ctx
        .command
        .iter()
        .map(|arg| {
            if ctx.args.harness.is_some() {
                crate::config::expand_argument(arg, slug, &tree.path, &prepared.brief, model)
                    .ok_or_else(|| Fail::Task("unknown placeholder".to_owned()))
            } else {
                Ok(substitute(arg, slug, &tree.path, &prepared.brief))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let launch = Launch {
        direct: ctx.args.harness.is_some(),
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
    let (out, code, spend) =
        run_with(ctx.cli, &exec, ctx.clock, ctx.env, &launch).map_err(broke("driver"))?;
    ctx.spend.extend(spend);
    if out.exit_code != 0 {
        return Err(Fail::Task(format!("driver stopped: {}", said(&out))));
    }
    if code != 0 {
        return Err(Fail::Task(format!("driver exited {code}")));
    }

    judged(
        verify::run(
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
    let trace = publish(ctx, pick, tree, &sha)?;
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

fn uncommitted(tree: &Worktree) -> Result<Option<String>, Fail> {
    let status = worktree::git(&tree.path, &["status", "--porcelain"]).map_err(fail("git"))?;
    let names: Vec<&str> = status.lines().filter_map(|line| line.get(3..)).collect();
    if names.is_empty() {
        return Ok(None);
    }
    let shown = names.iter().take(5).copied().collect::<Vec<_>>().join(", ");
    let more = names.len().saturating_sub(5);
    let tail = if more > 0 {
        format!(" (+{more} more)")
    } else {
        String::new()
    };
    Ok(Some(format!(
        "uncommitted changes the PR would not carry: {shown}{tail}"
    )))
}

fn publish(ctx: &Ctx, pick: &Pick, tree: &Worktree, sha: &str) -> Result<String, Fail> {
    if let Some(why) = uncommitted(tree)? {
        return Err(Fail::Task(why));
    }
    if ctx.args.no_pr {
        return Ok(format!("commit {sha}"));
    }
    worktree::git(&tree.path, &["push", "-u", "origin", &tree.branch]).map_err(fail("push"))?;
    let pushed = format!("left behind: branch {} pushed to origin", tree.branch);
    let args = pr_args(ctx, pick, sha).map_err(|failure| tag(failure, &pushed))?;
    let opened =
        judged(pr::run_in(&args, &tree.path), "pr").map_err(|failure| tag(failure, &pushed))?;
    Ok(
        match opened.stdout.lines().find(|line| !line.trim().is_empty()) {
            Some(url) => format!("PR {}", url.trim()),
            None => "PR opened".to_owned(),
        },
    )
}

fn block_task(ctx: &Ctx, pick: &Pick, reason: &str) -> Result<(), MedhaError> {
    block::run(
        ctx.cli,
        &BlockArgs {
            first: Some(pick.slug.clone()),
            second: None,
            project: Some(ctx.args.project.clone()),
            reason: Some(reason.to_owned()),
            force: false,
        },
        ctx.env,
    )
    .map(|_| ())
}

pub(super) fn work(ctx: &mut Ctx, pick: &Pick) -> (Verdict, String) {
    let prepared = match prepare(ctx, pick) {
        Ok(prepared) => prepared,
        Err(Early::NoSlot) => return (Verdict::NoSlot, String::new()),
        Err(Early::Skip(why)) => return (Verdict::Skipped(why), String::new()),
        Err(Early::Interrupted) => {
            let state = "not started; the task is untouched".to_owned();
            return (Verdict::Interrupted(state), String::new());
        }
    };
    match drive(ctx, pick, &prepared) {
        Ok(trace) => (Verdict::Review(trace), String::new()),
        Err(Fail::Interrupted(note)) => {
            let tree = &prepared.tree;
            let leftover = note.unwrap_or_else(|| format!("left behind: branch {}", tree.branch));
            let reason = format!(
                "interrupted · {leftover} · worktree {}",
                tree.path.display()
            );
            let state = match block_task(ctx, pick, &reason) {
                Ok(()) => format!("blocked: {reason}"),
                Err(err) => format!("still in-progress: could not block it ({err}); {reason}"),
            };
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
