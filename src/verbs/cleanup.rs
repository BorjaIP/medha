//! `medha cleanup`: the worktree a done or review task recorded is removed once it holds no work.
//!
//! `project.md` and the `archived.md` beside it are read alike, so a task archived before the
//! reaping does not keep its directory out of sight. A worktree is removed only when `git status
//! --porcelain` succeeds and prints nothing: one with changes, or one git cannot read, is kept.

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

/// The repository of a linked worktree that holds no work, or why `path` is kept.
fn reapable(path: &Path) -> Result<PathBuf, String> {
    match git_output(path, &["status", "--porcelain"]) {
        None => Err("git status failed".to_owned()),
        Some(changes) if !changes.is_empty() => Err("uncommitted changes".to_owned()),
        Some(_) => common_dir(path).ok_or_else(|| "not a linked worktree".to_owned()),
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

    // Every note is read before the first removal, so an error cannot drop the report of one.
    let mut docs = Vec::new();
    for file in &files {
        docs.push(Document::from_bytes(&read_snapshot(file)?)?);
        let archived = dir_of(file).join("archived.md");
        if archived.is_file() {
            docs.push(Document::from_bytes(&read_snapshot(&archived)?)?);
        }
    }

    let mut lines = String::new();
    let mut refused = 0;
    let mut prunes: Vec<PathBuf> = Vec::new();
    for doc in &docs {
        reap(doc, args.dry_run, &mut lines, &mut refused, &mut prunes);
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
        let outcome = reapable(path).and_then(|common| {
            if !dry_run {
                git_remove(&common, path)?;
                prunes.push(common);
                lines.push_str(&format!("removed {}\n", path.display()));
            }
            Ok(())
        });
        if let Err(why) = outcome {
            *refused += 1;
            lines.push_str(&format!("refused {}: {why}\n", path.display()));
        }
    }
}
