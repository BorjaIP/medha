//! `medha cleanup`: the worktree a done or review task recorded is removed once it holds no work.
//!
//! `project.md` and the `archived.md` beside it are read alike, so a task archived before the
//! reaping does not keep its directory out of sight. A dirty worktree is never touched: `git
//! status --porcelain` says whether the run left anything behind, and anything it cannot read
//! counts as nothing to keep.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::cli::{CleanupArgs, Cli};
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::{VerbOutput, dir_of, git_output, one_line, project_entries, read_snapshot};

/// The statuses whose worktree is no longer needed.
const CLOSED: [&str; 2] = ["done", "review"];

/// The git directory a linked worktree shares with its repository.
fn common_dir(worktree: &Path) -> Option<PathBuf> {
    let git_dir = git_output(worktree, &["rev-parse", "--git-dir"])?;
    let common = git_output(worktree, &["rev-parse", "--git-common-dir"])?;
    if common.is_empty() || common == git_dir {
        return None;
    }
    let dir = PathBuf::from(&common);
    let dir = if dir.is_absolute() {
        dir
    } else {
        worktree.join(dir)
    };
    dir.is_dir().then_some(dir)
}

/// A directory that is itself a repository, which is not a worktree anybody recorded.
fn is_work_tree(path: &Path) -> bool {
    git_output(path, &["rev-parse", "--is-inside-work-tree"]).as_deref() == Some("true")
}

/// A linked worktree carries a `.git` file; a `.git` directory is a checkout git cannot read.
fn looks_like_worktree(path: &Path) -> bool {
    path.join(".git")
        .symlink_metadata()
        .is_ok_and(|meta| meta.is_file())
}

/// What removing `path` would do: the repository to prune, or why it is left alone.
fn classify(path: &Path) -> Result<Option<PathBuf>, String> {
    match common_dir(path) {
        Some(common) => Ok(Some(common)),
        None if is_work_tree(path) => Err("not a linked worktree".to_owned()),
        None if !looks_like_worktree(path) => Err("no .git file: not a worktree".to_owned()),
        None => Ok(None),
    }
}

fn git_remove(common: &Path, path: &Path) -> Result<(), String> {
    let output = Command::new("git")
        .arg("--git-dir")
        .arg(common)
        .args(["worktree", "remove", "--force"])
        .arg(path)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("cannot run git: {err}"))?;
    if output.status.success() {
        return Ok(());
    }
    let why = one_line(&String::from_utf8_lossy(&output.stderr), true);
    Err(if why.is_empty() {
        "git worktree remove failed".to_owned()
    } else {
        format!("git worktree remove: {why}")
    })
}

/// Remove one path, returning the repository whose registration to prune.
fn remove(path: &Path, common: Option<PathBuf>) -> Result<Option<PathBuf>, String> {
    match common {
        Some(common) => git_remove(&common, path).map(|()| Some(common)),
        None => std::fs::remove_dir_all(path)
            .map(|()| None)
            .map_err(|err| format!("cannot remove: {err}")),
    }
}

/// # Errors
/// The [`MedhaError`] of whichever contract the call broke: an unlisted vault, a project
/// that is not kebab-case, or a project note that cannot be read.
pub fn run(
    cli: &Cli,
    args: &CleanupArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let files: Vec<PathBuf> = match args.project.as_deref() {
        Some(project) => vec![config::project_file(&vault, project)?],
        None => project_entries(&vault)?
            .into_iter()
            .map(|(_, file)| file)
            .collect(),
    };

    let mut lines = String::new();
    let mut refused = 0;
    let mut prunes: Vec<PathBuf> = Vec::new();
    for file in &files {
        let archived = dir_of(file).join("archived.md");
        let mut snapshots = vec![read_snapshot(file)?];
        if archived.is_file() {
            snapshots.push(read_snapshot(&archived)?);
        }
        for snapshot in snapshots {
            let doc = Document::from_bytes(&snapshot)?;
            reap(&doc, args.dry_run, &mut lines, &mut refused, &mut prunes);
        }
    }

    prunes.sort();
    prunes.dedup();
    for repo in &prunes {
        let _ = git_output(repo, &["worktree", "prune"]);
    }
    Ok(VerbOutput {
        stdout: lines,
        stderr: String::new(),
        exit_code: u8::from(refused > 0),
    })
}

/// Reap the worktrees of one note: `project.md` and the `archived.md` beside it look the same here.
fn reap(
    doc: &Document,
    dry_run: bool,
    lines: &mut String,
    refused: &mut usize,
    prunes: &mut Vec<PathBuf>,
) {
    for task in doc.tasks() {
        let Some(worktree) = task.block(&BlockKind::Worktree) else {
            continue;
        };
        if !CLOSED.contains(&task.status().unwrap_or_default()) {
            continue;
        }
        let path = worktree.value.trim();
        if path.is_empty() || !Path::new(path).exists() {
            continue;
        }
        let path = Path::new(path);
        if git_output(path, &["status", "--porcelain"]).is_some_and(|dirty| !dirty.is_empty()) {
            *refused += 1;
            lines.push_str(&format!(
                "refused {}: uncommitted changes\n",
                path.display()
            ));
            continue;
        }
        let common = match classify(path) {
            Ok(common) => common,
            Err(why) => {
                *refused += 1;
                lines.push_str(&format!("refused {}: {why}\n", path.display()));
                continue;
            }
        };
        if dry_run {
            lines.push_str(&format!("removed {}\n", path.display()));
            continue;
        }
        match remove(path, common) {
            Ok(common) => {
                prunes.extend(common);
                lines.push_str(&format!("removed {}\n", path.display()));
            }
            Err(why) => {
                *refused += 1;
                lines.push_str(&format!("refused {}: {why}\n", path.display()));
            }
        }
    }
}
