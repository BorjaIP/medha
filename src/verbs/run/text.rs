use std::path::{Path, PathBuf};

use crate::cli::PrArgs;
use crate::ledger::{BlockKind, Document, TaskBlock};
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

pub(super) struct Brief {
    intent: String,
    constraints: Vec<String>,
    pub(super) acceptance: String,
}

impl Brief {
    pub(super) fn read(doc: &Document, task: &TaskBlock) -> Self {
        let verbatim = |kind| {
            task.block(&kind).map_or_else(String::new, |block| {
                doc.render()[block.value_span.start..block.full_span.end]
                    .trim_end_matches(['\r', '\n'])
                    .to_owned()
            })
        };
        let mut constraints = task
            .fields("touch")
            .map(|field| format!("touch::{}", field.value))
            .collect::<Vec<_>>();
        let scope = verbatim(BlockKind::Scope);
        if !scope.is_empty() {
            constraints.push(format!("**Scope:** {scope}"));
        }
        Self {
            intent: verbatim(BlockKind::Description),
            constraints,
            acceptance: verbatim(BlockKind::Acceptance),
        }
    }
}

impl Pick {
    pub(super) fn sections(&self, ctx: &Ctx) -> String {
        let mut text = format!(
            "## Goal\n\n{}\n\n## Intent\n\n{}",
            self.title, self.brief.intent
        );
        if !self.brief.constraints.is_empty() || !ctx.limits.boundaries.is_empty() {
            text.push_str("\n\n## Constraints\n");
            for line in &self.brief.constraints {
                text.push_str(&format!("\n- {line}"));
            }
            for boundary in &ctx.limits.boundaries {
                text.push_str(&format!("\n- boundary: {boundary}"));
            }
        }
        text.push_str(&format!("\n\n## Acceptance\n\n{}", self.brief.acceptance));
        text
    }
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
        "# Task\n\nslug: {}\nproject: {}\n\n{}\n",
        pick.slug,
        ctx.args.project,
        pick.sections(ctx)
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
