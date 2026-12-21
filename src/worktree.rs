use std::fs;
use std::path::{Path, PathBuf};

use crate::error::MedhaError;

mod git;
pub(crate) use git::contention;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
    pub created: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorktreeStatus {
    pub clean: bool,
    pub ahead_commits: usize,
}

#[must_use]
pub fn is_task_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

#[must_use]
pub fn branch_name(slug: &str) -> String {
    format!("task/{slug}")
}

pub fn create(
    repo: &Path,
    base_dir: &Path,
    slug: &str,
    base_ref: &str,
) -> Result<Worktree, MedhaError> {
    create_for_run(repo, base_dir, slug, base_ref, false)
}

pub(crate) fn create_for_run(
    repo: &Path,
    base_dir: &Path,
    slug: &str,
    base_ref: &str,
    parallel: bool,
) -> Result<Worktree, MedhaError> {
    if !is_task_slug(slug) {
        return Err(MedhaError::Usage(format!(
            "`{slug}` is not a task slug: use lowercase letters, digits and single hyphens"
        )));
    }
    let branch = branch_name(slug);
    fs::create_dir_all(base_dir).map_err(|err| {
        MedhaError::Failure(format!("cannot create {}: {err}", base_dir.display()))
    })?;
    let base_dir = fs::canonicalize(base_dir).map_err(|err| {
        MedhaError::Failure(format!("cannot resolve {}: {err}", base_dir.display()))
    })?;
    let path = base_dir.join(slug);
    if path.exists() {
        if git::checked_out_at(repo, &path, &branch)? {
            return Ok(Worktree {
                path,
                branch,
                created: false,
            });
        }
        return Err(MedhaError::Conflict(format!(
            "{} exists and is not a worktree on {branch}",
            path.display()
        )));
    }
    guard_existing_branch(repo, &branch, base_ref)?;
    let target = path.to_string_lossy().into_owned();
    git::execute(
        repo,
        &["worktree", "add", "-B", &branch, &target, base_ref],
        parallel,
    )?;
    Ok(Worktree {
        path,
        branch,
        created: true,
    })
}

fn guard_existing_branch(repo: &Path, branch: &str, base_ref: &str) -> Result<(), MedhaError> {
    let full = format!("refs/heads/{branch}");
    if !git::succeeds(repo, &["rev-parse", "--verify", "--quiet", &full]) {
        return Ok(());
    }
    if git::succeeds(repo, &["merge-base", "--is-ancestor", &full, base_ref]) {
        return Ok(());
    }
    Err(MedhaError::Conflict(format!(
        "{branch} already has commits that {base_ref} does not contain; refusing to reset it"
    )))
}

pub fn git(dir: &Path, args: &[&str]) -> Result<String, MedhaError> {
    git::run(dir, args)
}

pub fn status(path: &Path) -> Result<WorktreeStatus, MedhaError> {
    let changes = git::run(path, &["status", "--porcelain", "--untracked-files=all"])?;
    let branch = git::run(path, &["symbolic-ref", "--short", "-q", "HEAD"]).ok();
    let exclude = branch.map(|name| format!("--exclude={name}"));
    let mut args = vec!["rev-list", "--count", "HEAD", "--not"];
    if let Some(exclude) = exclude.as_deref() {
        args.push(exclude);
    }
    args.extend(["--branches", "--remotes", "--tags"]);
    let count = git::run(path, &args)?;
    let ahead_commits = count
        .parse()
        .map_err(|_| MedhaError::Failure(format!("unexpected commit count `{count}`")))?;
    Ok(WorktreeStatus {
        clean: changes.is_empty(),
        ahead_commits,
    })
}

pub fn remove(repo: &Path, path: &Path) -> Result<(), MedhaError> {
    let state = status(path)?;
    if !state.clean {
        return Err(MedhaError::Refusal(format!(
            "{} has uncommitted or untracked files; refusing to remove it",
            path.display()
        )));
    }
    if state.ahead_commits > 0 {
        return Err(MedhaError::Refusal(format!(
            "{} has {} commit(s) that are on no other ref; refusing to remove it",
            path.display(),
            state.ahead_commits
        )));
    }
    let target = path.to_string_lossy().into_owned();
    git::run(repo, &["worktree", "remove", &target]).map(|_| ())
}
