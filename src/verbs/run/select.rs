use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::budget::{Budget, budget_of_line, turn_caps_of_line};
use crate::cli::Cli;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, TaskBlock};
use crate::verbs::ready::ready_tasks;
use crate::verbs::start::review_cap;
use crate::verbs::{
    Target, block, block_of, field_of, git_output, header_of, next_attempt, priority_rank,
};
use crate::worktree;

use super::fault::Early;
use super::{Ctx, Mode, retry};

pub(super) const INVALID_SLUG: &str = "the slug is not a task slug";

pub(super) fn task_wall(limit: Option<u64>) -> u64 {
    const DEFAULT: u64 = 60 * 60;
    limit.unwrap_or(DEFAULT).min(DEFAULT)
}

pub(super) struct Pick {
    pub(super) slug: String,
    pub(super) title: String,
    pub(super) kind: String,
    pub(super) description: String,
    pub(super) acceptance: String,
    base: Option<String>,
    predecessors: Vec<(String, String)>,
    attempt: u64,
    budget: Option<Budget>,
    pub(super) problem: Option<String>,
}

impl Pick {
    pub(super) fn tokens(&self, fallback: &Budget) -> Option<u64> {
        self.budget.as_ref().unwrap_or(fallback).tokens
    }

    pub(super) fn waiting_for_merge(&self, landed: impl Fn(&str) -> bool) -> Option<&str> {
        self.predecessors
            .iter()
            .find(|(_, trace)| !landed(trace))
            .map(|(slug, _)| slug.as_str())
    }

    pub(super) fn attempt_refusal(&self, fallback: &Budget, launches: u64) -> Option<String> {
        let cap = self.budget.as_ref().unwrap_or(fallback).attempts?;
        let attempt = self.attempt.saturating_add(launches);
        (attempt > cap).then(|| format!("refused: attempt {attempt} of {cap}"))
    }
}

pub(super) fn ordered(doc: &Document) -> Vec<Pick> {
    let mut tasks = ready_tasks(doc);
    tasks.sort_by_key(|task| (priority_rank(field_of(task, "priority")), task.header_line));
    tasks.into_iter().map(|task| pick(doc, task)).collect()
}

pub(super) fn pick(doc: &Document, task: &TaskBlock) -> Pick {
    let header = header_of(doc, task);
    let (budget, problem) = match (budget_of_line(header), turn_caps_of_line(header)) {
        (Err(why), _) | (_, Err(why)) => (None, Some(why)),
        (Ok(budget), Ok(_)) => (budget, None),
    };
    Pick {
        slug: field_of(task, "slug").to_owned(),
        base: base_token(header, task),
        title: block_of(task, &BlockKind::Title).to_owned(),
        kind: field_of(task, "type").to_owned(),
        description: block_of(task, &BlockKind::Description).to_owned(),
        acceptance: block_of(task, &BlockKind::Acceptance).to_owned(),
        budget,
        predecessors: crate::verbs::split_blockers(task)
            .0
            .into_iter()
            .filter_map(|slug| {
                let parent = doc.find_task(&slug).ok().flatten()?;
                let trace = block_of(parent, &BlockKind::Trace);
                (parent.status() != Some("done") || !crate::verbs::queue::prs_of(trace).is_empty())
                    .then(|| (slug, trace.to_owned()))
            })
            .collect(),
        attempt: next_attempt(doc, task),
        problem,
    }
}

fn base_token(header: &str, task: &TaskBlock) -> Option<String> {
    [
        header,
        block_of(task, &BlockKind::Description),
        block_of(task, &BlockKind::Acceptance),
    ]
    .into_iter()
    .flat_map(|text| text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';')))
    .filter_map(|word| word.strip_prefix("base::"))
    .next_back()
    .map(str::to_owned)
}

fn pin(repo: &Path, token: &str) -> Option<String> {
    git_output(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{token}^{{commit}}"),
        ],
    )
}

fn note_bad_base(ctx: &Ctx, pick: &Pick) -> Result<(), MedhaError> {
    let target = crate::verbs::resolve_target(
        ctx.cli.vault.as_deref(),
        Some(&ctx.args.project),
        [Some(&pick.slug), None],
        ctx.env,
    )?;
    let options = super::LockOptions::from_env(ctx.env, ctx.cli.wait.as_deref())?;
    let _guard = super::lock::acquire_with(&target.project_dir, &options, ctx.env)?;
    let before = crate::verbs::read_snapshot(&target.file)?;
    let mut doc = Document::from_bytes(&before)?;
    let task = doc.require_task(&pick.slug)?;
    if task.status() == Some("backlog")
        && base_token(header_of(&doc, task), task) == pick.base
        && !task
            .blocks_of(&BlockKind::Note)
            .any(|b| b.value == "bad-base")
    {
        doc.append_block(&pick.slug, BlockKind::Note, "bad-base")?;
        crate::verbs::commit(&target.file, doc.render_bytes(), Some(&before))?;
    }
    Ok(())
}

pub(super) fn checkout(ctx: &Ctx, pick: &Pick, mode: Mode) -> Result<worktree::Worktree, Early> {
    let parallel = ctx.args.parallel.unwrap_or(1) > 1;
    let pinned = match (mode, &pick.base) {
        (Mode::Fresh, Some(token)) => {
            let Some(sha) = pin(ctx.repo, token) else {
                retry::step(parallel, || note_bad_base(ctx, pick))
                    .map_err(|err| Early::Skip(format!("bad-base: cannot record note: {err}")))?;
                return Err(Early::Skip("bad-base".into()));
            };
            Some(sha)
        }
        _ => None,
    };
    let from = pinned.as_deref().unwrap_or(&ctx.base.from);
    let base_dir = ctx.repo.join(".medha").join("wt");
    let tree = retry::step(parallel, || {
        retry::refs(ctx, || {
            worktree::create_for_run(ctx.repo, &base_dir, &pick.slug, from, parallel)
        })
    })
    .map_err(|err| Early::Skip(format!("worktree: {err}")))?;
    if !tree.created && pinned.is_some() && pin(&tree.path, "HEAD") != pinned {
        return Err(Early::Skip(
            "worktree: HEAD differs from the pinned base".into(),
        ));
    }
    Ok(tree)
}

pub(super) fn skip_reason(pick: &Pick, fallback: bool) -> Option<String> {
    if pick.description.trim().is_empty() && pick.acceptance.trim().is_empty() {
        return Some("skipped: no-brief".into());
    }
    match &pick.problem {
        Some(why) => Some(format!("skipped: {why}")),
        None if !pick.budget.as_ref().map_or(fallback, caps_a_run) => {
            Some("skipped: no budget".to_owned())
        }
        None => None,
    }
}

pub(super) fn caps_a_run(fallback: &Budget) -> bool {
    fallback.tokens.is_some() || fallback.wall.is_some()
}

pub(super) fn review_state(doc: &Document) -> (usize, usize) {
    let in_review = doc
        .tasks()
        .iter()
        .filter(|task| task.status() == Some("review"))
        .count();
    (in_review, review_cap(doc).0)
}

pub(super) fn repo_root() -> Result<PathBuf, MedhaError> {
    git_output(Path::new("."), &["rev-parse", "--show-toplevel"])
        .and_then(|top| std::fs::canonicalize(top).ok())
        .ok_or_else(|| MedhaError::Usage("medha run starts inside a git repository".to_owned()))
}

fn common_dir(dir: &Path) -> Option<PathBuf> {
    let raw = git_output(dir, &["rev-parse", "--git-common-dir"])?;
    let path = Path::new(&raw);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    };
    std::fs::canonicalize(path).ok()
}

pub(super) fn same_repo(here: &Path, declared: &Path) -> bool {
    matches!((common_dir(here), common_dir(declared)), (Some(a), Some(b)) if a == b)
}

pub(super) fn worktree_path(repo: &Path, slug: &str) -> PathBuf {
    repo.join(".medha").join("wt").join(slug)
}

pub(super) fn schedule(
    doc: &Document,
    project: &str,
    repo: &Path,
    fallback: bool,
    tasks: usize,
) -> String {
    let (in_review, cap) = review_state(doc);
    let mut out = format!(
        "schedule for {project}: up to {tasks} task(s), review slots free {} of {cap}\n",
        cap.saturating_sub(in_review)
    );
    let picks = ordered(doc);
    if picks.is_empty() {
        out.push_str("nothing is ready\n");
    }
    for (at, pick) in picks.iter().enumerate() {
        if !worktree::is_task_slug(&pick.slug) {
            out.push_str(&format!("{}. skipped: {INVALID_SLUG}\n", at + 1));
            continue;
        }
        let note = skip_reason(pick, fallback)
            .or_else(|| {
                pick.base
                    .as_ref()
                    .filter(|token| pin(repo, token).is_none())
                    .map(|_| "skipped: bad-base".into())
            })
            .map_or_else(String::new, |why| format!(" ({why})"));
        out.push_str(&format!(
            "{}. {} -> {}{note}\n",
            at + 1,
            pick.slug,
            worktree_path(repo, &pick.slug).display()
        ));
    }
    out
}

pub(super) fn block_invalid(
    cli: &Cli,
    file: &Path,
    project_dir: &Path,
    slug: String,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<String, String> {
    let target = Target {
        file: file.to_path_buf(),
        project_dir: project_dir.to_path_buf(),
        slug,
    };
    match block::apply(
        cli,
        &target,
        INVALID_SLUG,
        block::Policy::BacklogOnly,
        env,
        false,
    ) {
        Ok(_) => Ok(format!("blocked: {INVALID_SLUG}; execution skipped\n")),
        Err(err) => Err(format!("could not block invalid slug: {err}\n")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passing_review_does_not_release_a_stacked_pr_before_landing()
    -> Result<(), Box<dyn std::error::Error>> {
        let doc = Document::from_bytes(b"- [ ] #task owner::agent status::review slug::parent\n  **Run:** outcome passed\n  **Trace:** PR #7\n- [ ] #task owner::agent status::backlog slug::child blocked_by::parent\n")?;
        let child = pick(&doc, doc.require_task("child")?);
        assert_eq!(child.waiting_for_merge(|_| false), Some("parent"));
        assert_eq!(child.waiting_for_merge(|trace| trace == "PR #7"), None);
        Ok(())
    }
}
