use std::path::{Path, PathBuf};

use crate::cli::PrArgs;
use crate::verbs::VerbOutput;

use super::fault::{Fail, fail};
use super::select::Pick;
use super::worker::Ctx;

pub(super) fn unmeasured(out: &VerbOutput) -> Option<String> {
    let line = out
        .stdout
        .lines()
        .find_map(|line| line.strip_prefix("baseline: "))?;
    line.starts_with("skipped").then(|| {
        let mut parts = line.split(" · ");
        let verdict = parts.next().unwrap_or_default();
        let cause = parts.next().unwrap_or_default();
        format!("baseline {verdict}: {cause}")
    })
}

pub(super) fn substitute(arg: &str, slug: &str, tree: &Path, brief: &Path) -> String {
    arg.replace("{slug}", slug)
        .replace("{worktree}", &tree.display().to_string())
        .replace("{brief}", &brief.display().to_string())
}

pub(super) fn write_brief(ctx: &Ctx, pick: &Pick) -> Result<PathBuf, Fail> {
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

pub(super) fn pr_args(ctx: &Ctx, pick: &Pick, sha: &str) -> Result<PrArgs, Fail> {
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
            if ctx.base.ci {
                format!(
                    "ok  {} required status checks configured; CI pending at {sha}\n",
                    pick.slug
                )
            } else {
                format!("ok  {} acceptance command passed at {sha}\n", pick.slug)
            },
        )?,
        closes: None,
        base: ctx.base.name.clone(),
        draft: ctx
            .goal
            .as_ref()
            .is_some_and(|g| g.code != crate::exit::LOOP_GOAL),
        no_auto: false,
        dry_run: false,
    })
}
