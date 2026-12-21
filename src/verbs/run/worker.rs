use std::ffi::OsString;
use std::fmt::Display;
use std::path::Path;

use crate::budget::Budget;
use crate::cli::{BlockArgs, Cli, ExecArgs, PrArgs, ReviewArgs, RunArgs, StartArgs, VerifyArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::exit;
use crate::verbs::exec::{Launch, run_with};
use crate::verbs::{VerbOutput, block, git_output, pr, review, start, verify};
use crate::worktree;

use super::select::{Pick, worktree_path};

pub(super) struct Ctx<'a> {
    pub(super) cli: &'a Cli,
    pub(super) args: &'a RunArgs,
    pub(super) clock: &'a dyn Clock,
    pub(super) env: &'a dyn Fn(&str) -> Option<OsString>,
    pub(super) repo: &'a Path,
    pub(super) run_id: &'a str,
    pub(super) fallback: Budget,
}

pub(super) enum Verdict {
    Skipped(String),
    Review(String),
    Blocked(String),
    NoSlot,
}

enum Fail {
    Skip(String),
    NoSlot,
    Task(String),
}

fn fail<E: Display>(what: &str) -> impl FnOnce(E) -> Fail + '_ {
    move |err| Fail::Task(format!("{what}: {err}"))
}

fn said(out: &VerbOutput) -> String {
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

fn judged(result: Result<VerbOutput, MedhaError>, what: &str) -> Result<VerbOutput, Fail> {
    let out = result.map_err(fail(what))?;
    if out.exit_code == 0 {
        Ok(out)
    } else {
        Err(Fail::Task(format!("{what}: {}", said(&out))))
    }
}

fn substitute(arg: &str, slug: &str, tree: &Path, brief: &Path) -> String {
    arg.replace("{slug}", slug)
        .replace("{worktree}", &tree.display().to_string())
        .replace("{brief}", &brief.display().to_string())
}

fn write_brief(ctx: &Ctx, pick: &Pick) -> Result<std::path::PathBuf, Fail> {
    let state = ctx.repo.join(".medha");
    let briefs = state.join("briefs");
    std::fs::create_dir_all(&briefs).map_err(fail("cannot create .medha/briefs"))?;
    let ignore = state.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(&ignore, "*\n").map_err(fail("cannot write .medha/.gitignore"))?;
    }
    let path = briefs.join(format!("{}.md", pick.slug));
    let text = format!(
        "# {}\n\nslug: {}\nproject: {}\n\n## Description\n\n{}\n\n## Acceptance\n\n{}\n",
        pick.title, pick.slug, ctx.args.project, pick.description, pick.acceptance
    );
    std::fs::write(&path, text).map_err(fail("cannot write the brief"))?;
    Ok(path)
}

fn default_base(repo: &Path) -> String {
    git_output(
        repo,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .and_then(|head| head.strip_prefix("origin/").map(str::to_owned))
    .filter(|name| !name.is_empty())
    .unwrap_or_else(|| "main".to_owned())
}

fn pr_args(ctx: &Ctx, pick: &Pick, sha: &str) -> Result<PrArgs, Fail> {
    let dir = ctx.repo.join(".medha").join("pr").join(&pick.slug);
    std::fs::create_dir_all(&dir).map_err(fail("cannot create .medha/pr"))?;
    let kind = match pick.kind.as_str() {
        "feature" => "feat",
        "fix" => "fix",
        "research" => "docs",
        _ => "chore",
    };
    let title = pick.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let subject = if title.is_empty() {
        pick.slug.clone()
    } else {
        title
    };
    let write = |name: &str, text: String| {
        let path = dir.join(name);
        std::fs::write(&path, text)
            .map(|()| path)
            .map_err(fail("cannot write the pull request text"))
    };
    let why = if pick.description.is_empty() {
        pick.title.clone()
    } else {
        pick.description.clone()
    };
    Ok(PrArgs {
        title: format!("{kind}({}): {subject}", pick.slug),
        what_file: write(
            "what.md",
            format!(
                "{subject}\n\nTask `{}` of {}.\n",
                pick.slug, ctx.args.project
            ),
        )?,
        why_file: write("why.md", format!("{why}\n"))?,
        verified_file: write(
            "verified.md",
            format!("ok  {} acceptance command passed at {sha}\n", pick.slug),
        )?,
        closes: None,
        base: default_base(ctx.repo),
        draft: false,
        no_auto: true,
        dry_run: false,
    })
}

fn attempt(ctx: &Ctx, pick: &Pick) -> Result<String, Fail> {
    let slug = pick.slug.as_str();
    let project = ctx.args.project.as_str();
    let brief = write_brief(ctx, pick)?;
    let base_dir = ctx.repo.join(".medha").join("wt");
    let tree = worktree::create(ctx.repo, &base_dir, slug, "HEAD").map_err(fail("worktree"))?;
    let base = worktree::git(&tree.path, &["rev-parse", "HEAD"]).map_err(fail("worktree"))?;
    let shown = worktree_path(ctx.repo, slug);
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
            project: Some(project.to_owned()),
            run: Some(body),
            override_wip: None,
            no_baseline: None,
            resume: false,
            worktree: Some(shown.display().to_string()),
            harness: None,
            tier: None,
            escalate: None,
            ask: Vec::new(),
            answer: Vec::new(),
        },
        ctx.clock,
        ctx.env,
    );
    match started {
        Err(err) if err.code() == exit::REVIEW_CAP => return Err(Fail::NoSlot),
        Err(err) => return Err(Fail::Skip(format!("start: {err}"))),
        Ok(out) if out.exit_code != 0 => return Err(Fail::Skip(format!("start: {}", said(&out)))),
        Ok(_) => {}
    }

    let command = ctx
        .args
        .command
        .iter()
        .map(|arg| substitute(arg, slug, &tree.path, &brief))
        .collect();
    let launch = Launch {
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
    let (out, code) =
        run_with(ctx.cli, &exec, ctx.clock, ctx.env, &launch).map_err(fail("driver"))?;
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
    let trace = if ctx.args.no_pr {
        format!("commit {sha}")
    } else {
        worktree::git(&tree.path, &["push", "-u", "origin", &tree.branch]).map_err(fail("push"))?;
        let opened = judged(pr::run_in(&pr_args(ctx, pick, &sha)?, &tree.path), "pr")?;
        match opened.stdout.lines().find(|line| !line.trim().is_empty()) {
            Some(url) => format!("PR {}", url.trim()),
            None => "PR opened".to_owned(),
        }
    };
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
    )?;
    Ok(trace)
}

pub(super) fn work(ctx: &Ctx, pick: &Pick) -> (Verdict, String) {
    match attempt(ctx, pick) {
        Ok(trace) => (Verdict::Review(trace), String::new()),
        Err(Fail::Skip(why)) => (Verdict::Skipped(why), String::new()),
        Err(Fail::NoSlot) => (Verdict::NoSlot, String::new()),
        Err(Fail::Task(reason)) => {
            let blocked = block::run(
                ctx.cli,
                &BlockArgs {
                    first: Some(pick.slug.clone()),
                    second: None,
                    project: Some(ctx.args.project.clone()),
                    reason: Some(reason.clone()),
                    force: false,
                },
                ctx.env,
            );
            let warning = match blocked {
                Ok(_) => String::new(),
                Err(err) => format!("could not block {}: {err}\n", pick.slug),
            };
            (Verdict::Blocked(reason), warning)
        }
    }
}
