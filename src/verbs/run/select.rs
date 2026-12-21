use std::path::{Path, PathBuf};

use crate::budget::{budget_of_line, turn_caps_of_line};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::ready::ready_tasks;
use crate::verbs::start::review_cap;
use crate::verbs::{block_of, field_of, git_output, header_of, priority_rank};
use crate::worktree;

pub(super) const INVALID_SLUG: &str = "the slug is not a task slug";

pub(super) struct Pick {
    pub(super) slug: String,
    pub(super) title: String,
    pub(super) kind: String,
    pub(super) description: String,
    pub(super) acceptance: String,
    pub(super) capped: bool,
    pub(super) problem: Option<String>,
}

pub(super) fn ordered(doc: &Document) -> Vec<Pick> {
    let mut tasks = ready_tasks(doc);
    tasks.sort_by_key(|task| (priority_rank(field_of(task, "priority")), task.header_line));
    tasks
        .into_iter()
        .map(|task| {
            let header = header_of(doc, task);
            let (capped, problem) = match (budget_of_line(header), turn_caps_of_line(header)) {
                (Err(why), _) | (_, Err(why)) => (false, Some(why)),
                (Ok(budget), Ok(turns)) => {
                    let declared = budget.is_some_and(|b| {
                        b.tokens.is_some()
                            || b.wall.is_some()
                            || b.attempts.is_some()
                            || b.calls.is_some()
                    });
                    (declared || turns.is_some(), None)
                }
            };
            Pick {
                slug: field_of(task, "slug").to_owned(),
                title: block_of(task, &BlockKind::Title).to_owned(),
                kind: field_of(task, "type").to_owned(),
                description: block_of(task, &BlockKind::Description).to_owned(),
                acceptance: block_of(task, &BlockKind::Acceptance).to_owned(),
                capped,
                problem,
            }
        })
        .collect()
}

pub(super) fn skip_reason(pick: &Pick, fallback: bool) -> Option<String> {
    match &pick.problem {
        Some(why) => Some(format!("skipped: {why}")),
        None if !pick.capped && !fallback => Some("skipped: no budget".to_owned()),
        None => None,
    }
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
