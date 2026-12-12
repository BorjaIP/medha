//! Which tree a run is judged in: the one its **Run:** line names, else `repo`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, TaskBlock};
use crate::verbs::git_output;

/// The checkout the latest run of this task was started in, else `repo`. A worktree run judged
/// in the project checkout would bless the wrong tree.
pub(super) fn checkout_of(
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

/// A worktree this repository registered is a checkout it chose, wherever it lives on disk.
fn registered_worktree(repo: &Path, real: &Path) -> bool {
    git_output(repo, &["worktree", "list", "--porcelain"]).is_some_and(|list| {
        list.lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .filter_map(|path| std::fs::canonicalize(path).ok())
            .any(|path| path == real)
    })
}
