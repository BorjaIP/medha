//! `medha cleanup`: the worktree a done or review task ran in is removed once it holds no work.
//!
//! A task names its tree in a `**Worktree:**` block or in the `checkout:` of a `**Run:**` line;
//! `project.md` and the `archived.md` beside it are read alike. A path is removed only when it is
//! a registered linked worktree, `git status --porcelain` succeeds and prints nothing, no open
//! task names it as one, and — when any review task named it, even beside a done one — its branch
//! has no open pull request left on `gh`.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::cli::{CleanupArgs, Cli};
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, TaskBlock};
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

/// Whether `git worktree list` of the repository `path` belongs to names `path` itself.
fn registered(path: &Path) -> bool {
    let Ok(real) = std::fs::canonicalize(path) else {
        return false;
    };
    git_output(path, &["worktree", "list", "--porcelain"]).is_some_and(|list| {
        list.lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .any(|listed| std::fs::canonicalize(listed).is_ok_and(|listed| listed == real))
    })
}

/// Why a review task's worktree may go: its branch has no open pull request on `gh`.
fn no_open_pr(path: &Path) -> Result<String, String> {
    let branch = git_output(path, &["symbolic-ref", "--short", "-q", "HEAD"])
        .filter(|branch| !branch.is_empty())
        .ok_or_else(|| "in review on a detached HEAD".to_owned())?;
    let output = Command::new("gh")
        .args(["pr", "list", "--head", &branch, "--state", "open"])
        .args(["--json", "number", "--jq", "length"])
        .current_dir(path)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output();
    let output = match output {
        Ok(output) => output,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Err("in review and gh is not available".to_owned());
        }
        Err(err) => return Err(format!("cannot run gh: {err}")),
    };
    if !output.status.success() {
        let why = one_line(&String::from_utf8_lossy(&output.stderr), true);
        return Err(format!("in review and gh pr list failed: {why}"));
    }
    if String::from_utf8_lossy(&output.stdout).trim() == "0" {
        Ok(format!("no open pull request for {branch}"))
    } else {
        Err(format!("{branch} still has an open pull request"))
    }
}

/// The repository to prune and why `path` may go, `None` for a main checkout a run line named,
/// or why `path` is kept.
fn eligible(path: &Path, tree: &Tree) -> Result<Option<(PathBuf, String)>, String> {
    let changes = git_output(path, &["status", "--porcelain"]).ok_or("git status failed")?;
    let Some(common) = common_dir(path) else {
        return if tree.recorded {
            Err("not a linked worktree".to_owned())
        } else {
            Ok(None)
        };
    };
    if !changes.is_empty() {
        return Err("uncommitted changes".to_owned());
    }
    if !registered(path) {
        return Err("not a registered worktree".to_owned());
    }
    let why = if tree.review {
        no_open_pr(path)?
    } else {
        "task done".to_owned()
    };
    Ok(Some((common, why)))
}

/// Every closed task that named one path.
#[derive(Default)]
struct Tree {
    /// A review task named it, so its branch must have no open pull request.
    review: bool,
    /// A `**Worktree:**` block named it, so it must be a linked worktree.
    recorded: bool,
}

/// The paths a task names, each with whether a `**Worktree:**` block named it.
fn trees_of(task: &TaskBlock) -> impl Iterator<Item = (&str, bool)> {
    let recorded = task
        .block(&BlockKind::Worktree)
        .map(|block| (block.value.trim(), true));
    let runs = task.blocks_of(&BlockKind::Run).filter_map(|run| {
        run.value
            .split('\u{b7}')
            .find_map(|part| part.trim().strip_prefix("checkout:"))
            .map(|path| (path.trim(), false))
    });
    recorded
        .into_iter()
        .chain(runs)
        .filter(|(path, _)| !path.is_empty())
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

    let mut docs = Vec::new();
    for file in &files {
        docs.push(Document::from_bytes(&read_snapshot(file)?)?);
        let archived = dir_of(file).join("archived.md");
        if archived.is_file() {
            docs.push(Document::from_bytes(&read_snapshot(&archived)?)?);
        }
    }

    let mut open = HashSet::new();
    let mut closed: BTreeMap<&str, Tree> = BTreeMap::new();
    for task in docs.iter().flat_map(Document::tasks) {
        let status = task.status().unwrap_or_default();
        for (path, recorded) in trees_of(task) {
            if CLOSED.contains(&status) {
                let tree = closed.entry(path).or_default();
                tree.review |= status == "review";
                tree.recorded |= recorded;
            } else {
                open.insert(path);
            }
        }
    }

    let mut lines = String::new();
    let mut refused = 0;
    let mut prunes: Vec<PathBuf> = Vec::new();
    for (raw, tree) in &closed {
        let path = Path::new(raw);
        if !path.exists() {
            continue;
        }
        let outcome = if !path.is_absolute() {
            Err("not an absolute path".to_owned())
        } else if open.contains(raw) && common_dir(path).is_some() {
            Err("an open task still names it".to_owned())
        } else {
            eligible(path, tree)
        };
        let outcome = outcome.and_then(|found| {
            let Some((common, why)) = found else {
                return Ok(());
            };
            if args.dry_run {
                lines.push_str(&format!("would remove {}: {why}\n", path.display()));
            } else {
                git_remove(&common, path)?;
                prunes.push(common);
                lines.push_str(&format!("removed {}\n", path.display()));
            }
            Ok(())
        });
        if let Err(why) = outcome {
            refused += 1;
            lines.push_str(&format!("refused {}: {why}\n", path.display()));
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
