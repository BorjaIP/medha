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

pub(super) const INVALID_SLUG: &str = "the slug is not a task slug";

pub(super) struct Pick {
    pub(super) slug: String,
    pub(super) title: String,
    pub(super) kind: String,
    pub(super) description: String,
    pub(super) acceptance: String,
    pub(super) capped: bool,
    attempt: u64,
    budget: Option<Budget>,
    pub(super) problem: Option<String>,
}

impl Pick {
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
    let (budget, capped, problem) = match (budget_of_line(header), turn_caps_of_line(header)) {
        (Err(why), _) | (_, Err(why)) => (None, false, Some(why)),
        (Ok(budget), Ok(turns)) => {
            let declared = budget.as_ref().is_some_and(caps_a_run);
            (budget, declared || turns.is_some(), None)
        }
    };
    Pick {
        slug: field_of(task, "slug").to_owned(),
        title: block_of(task, &BlockKind::Title).to_owned(),
        kind: field_of(task, "type").to_owned(),
        description: block_of(task, &BlockKind::Description).to_owned(),
        acceptance: block_of(task, &BlockKind::Acceptance).to_owned(),
        budget,
        attempt: next_attempt(doc, task),
        capped,
        problem,
    }
}

pub(super) fn skip_reason(pick: &Pick, fallback: bool) -> Option<String> {
    match &pick.problem {
        Some(why) => Some(format!("skipped: {why}")),
        None if !pick.capped && !fallback => Some("skipped: no budget".to_owned()),
        None => None,
    }
}

pub(super) fn caps_a_run(fallback: &Budget) -> bool {
    fallback.tokens.is_some() || fallback.wall.is_some() || fallback.cents.is_some()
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
        let note = skip_reason(pick, fallback).map_or_else(String::new, |why| format!(" ({why})"));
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
