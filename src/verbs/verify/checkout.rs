use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, TaskBlock};
use crate::verbs::git_output;

pub(crate) fn checkout_of(
    task: &TaskBlock,
    repo: PathBuf,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, MedhaError> {
    let Some(named) = task.last_block(&BlockKind::Run).and_then(|run| {
        run.value
            .split('\u{b7}')
            .find_map(|part| part.trim().strip_prefix("checkout:"))
    }) else {
        return Ok(repo);
    };
    let path = PathBuf::from(named.trim());
    let refuse = |why: &str| {
        Err(MedhaError::Refusal(format!(
            "refusing: checkout '{}' {why}",
            path.display()
        )))
    };
    let Some(real) = std::fs::canonicalize(&path)
        .ok()
        .filter(|_| path.is_absolute())
    else {
        return refuse("is not an absolute path that exists");
    };
    if git_output(&path, &["rev-parse", "--is-inside-work-tree"]).as_deref() != Some("true") {
        return refuse("is not a git work tree");
    }
    let inside = git_output(&repo, &["rev-parse", "--show-toplevel"])
        .and_then(|root| std::fs::canonicalize(root).ok())
        .is_some_and(|root| real.starts_with(root));
    if !inside && !registered_worktree(&repo, &real) && !config::read_land(env)?.allow_outside {
        return refuse(
            "is outside the repository root, is not a worktree of it, and land.allow_outside is not true",
        );
    }
    Ok(path)
}

fn registered_worktree(repo: &Path, real: &Path) -> bool {
    git_output(repo, &["worktree", "list", "--porcelain"]).is_some_and(|list| {
        list.lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .filter_map(|path| std::fs::canonicalize(path).ok())
            .any(|path| path == real)
    })
}

fn run_segment<'a>(task: &'a TaskBlock, prefix: &str) -> Option<&'a str> {
    task.last_block(&BlockKind::Run).and_then(|run| {
        run.value
            .split('\u{b7}')
            .find_map(|part| part.trim().strip_prefix(prefix))
            .map(str::trim)
    })
}

pub(crate) fn branch_note(task: &TaskBlock, dir: &Path) -> Result<Option<String>, MedhaError> {
    let Some(named) = run_segment(task, "branch ") else {
        return Ok(None);
    };
    let ref_name = format!("refs/heads/{named}");
    if git_output(dir, &["rev-parse", "--verify", "-q", &ref_name]).is_none() {
        return Ok(Some(format!(
            "note: branch {named} no longer exists; judging {} without the branch check\n",
            dir.display()
        )));
    }
    match git_output(dir, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        Some(head) if head == named => Ok(None),
        head => Err(MedhaError::Refusal(format!(
            "refusing: checkout '{}' is on {}, not on {named}",
            dir.display(),
            head.as_deref().unwrap_or("no branch")
        ))),
    }
}

pub(crate) fn receipt_on_branch(
    task: &TaskBlock,
    dir: &Path,
    sha: &str,
) -> Result<Option<String>, MedhaError> {
    let Some(named) = run_segment(task, "branch ") else {
        return Ok(None);
    };
    let has = |name: &str| {
        git_output(
            dir,
            &["rev-parse", "--verify", "-q", &format!("{name}^{{commit}}")],
        )
        .is_some()
    };
    if !has(&format!("refs/heads/{named}")) {
        return Ok(Some(format!(
            "note: branch {named} no longer exists; reviewing without the branch check\n"
        )));
    }
    let within = |ancestor: &str, of: &str| {
        git_output(dir, &["merge-base", "--is-ancestor", ancestor, of]).is_some()
    };
    if has(sha) && !within(sha, &format!("refs/heads/{named}")) {
        return Err(MedhaError::Refusal(format!(
            "refusing to review: the pass at {sha} is not on {named}"
        )));
    }
    if let Some(base) = run_segment(task, "base ").filter(|base| has(base))
        && has(sha)
        && within(sha, base)
    {
        return Err(MedhaError::Refusal(format!(
            "refusing to review: the pass at {sha} predates the work ({named} was cut at {base})"
        )));
    }
    Ok(None)
}
