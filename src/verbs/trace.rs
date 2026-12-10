//! `medha trace start` and `medha trace finish`: deterministic git metadata
//! for a task run.
//!
//! Replaces `scripts/medha-trace.sh`. Read-only: no lock, no file written.
//! Every `git` call passes `-C <repo>` and `GIT_TERMINAL_PROMPT=0`.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::json;

use crate::cli::{Cli, TraceAction};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::verbs::{Ran, VerbOutput, git_output, json_pretty, run_with_timeout, stamp};

/// The empty tree, the base of a diff when the repository had no commits at the start.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbf2158";
/// How long `gh` gets to answer.
const GH_TIMEOUT: Duration = Duration::from_secs(15);

/// The top level of the repository that holds `path`.
fn resolve_repo(path: &Path) -> Result<PathBuf, MedhaError> {
    if !path.is_dir() {
        return Err(MedhaError::Usage(format!(
            "not a directory: {}",
            path.display()
        )));
    }
    git_output(path, &["rev-parse", "--show-toplevel"])
        .filter(|top| !top.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| MedhaError::Usage(format!("not a git repository: {}", path.display())))
}

/// The branch, `detached@<sha>` or `(no commits)`.
fn branch_of(repo: &Path) -> String {
    let named = git_output(repo, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    if !named.is_empty() && named != "HEAD" {
        return named;
    }
    let symbolic = git_output(repo, &["symbolic-ref", "--short", "-q", "HEAD"]).unwrap_or_default();
    if !symbolic.is_empty() {
        return symbolic;
    }
    match git_output(repo, &["rev-parse", "--short", "HEAD"]).filter(|sha| !sha.is_empty()) {
        Some(sha) => format!("detached@{sha}"),
        None => "(no commits)".to_owned(),
    }
}

/// `(odd/tasks/<name>.md, blob hash)` for every markdown file directly in
/// `odd/tasks`, in byte order of the path (`LC_ALL=C sort`).
fn snapshot(repo: &Path) -> Vec<(String, String)> {
    let dir = repo.join("odd").join("tasks");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut docs: Vec<(String, String)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.ends_with(".md").then(|| {
                let hash = git_output(
                    repo,
                    &["hash-object", "--", &entry.path().to_string_lossy()],
                )
                .unwrap_or_default();
                (format!("odd/tasks/{name}"), hash)
            })
        })
        .collect();
    docs.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    docs
}

fn shortstat(repo: &Path, args: &[&str]) -> String {
    git_output(repo, args)
        .unwrap_or_default()
        .trim_start_matches(' ')
        .to_owned()
}

/// The link to open a document from Windows: `wslpath -w` when it exists, else the plain path.
fn unc_link(full: &str) -> String {
    Command::new("wslpath")
        .arg("-w")
        .arg(full)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|link| !link.is_empty())
        .unwrap_or_else(|| full.to_owned())
}

/// `#<n> <url>` of the pull request of the branch, or nothing. Never fails.
fn pull_request(repo: &Path, branch: &str) -> String {
    if branch.starts_with("detached@") || branch == "(no commits)" {
        return String::new();
    }
    let mut command = Command::new("gh");
    command
        .args([
            "pr",
            "list",
            "--head",
            branch,
            "--json",
            "number,url",
            "--jq",
        ])
        .arg(r##".[0] | select(.) | "#\(.number) \(.url)""##)
        .current_dir(repo);
    match run_with_timeout(command, GH_TIMEOUT, true) {
        Ran::Exited { code: 0, stdout } => stdout.trim_end_matches(['\r', '\n']).to_owned(),
        _ => String::new(),
    }
}

/// # Errors
/// [`MedhaError::Usage`] for a path that is not a git repository or an unreadable snapshot file.
pub fn run(
    cli: &Cli,
    action: &TraceAction,
    clock: &dyn Clock,
    _env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    match action {
        TraceAction::Start { repo } => start(cli, repo, clock),
        TraceAction::Finish {
            repo,
            base_sha,
            start_output_file,
            slug,
            pr,
        } => finish(
            cli,
            repo,
            base_sha,
            start_output_file,
            slug.as_deref(),
            *pr,
            clock,
        ),
    }
}

fn start(cli: &Cli, repo: &Path, clock: &dyn Clock) -> Result<VerbOutput, MedhaError> {
    let repo = resolve_repo(repo)?;
    let branch = branch_of(&repo);
    let base = git_output(&repo, &["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    let started = stamp(clock);
    let docs = snapshot(&repo);
    let repo_text = repo.display().to_string();

    if cli.json {
        let snapshots: Vec<_> = docs
            .iter()
            .map(|(path, hash)| json!({"hash": hash, "path": path}))
            .collect();
        return Ok(VerbOutput::new(
            json_pretty(&json!({
                "base": base,
                "branch": branch,
                "odd_snapshots": snapshots,
                "repo": repo_text,
                "started": started,
            })),
            String::new(),
        ));
    }
    let mut out = format!("repo={repo_text}\nbranch={branch}\nbase={base}\nstarted={started}\n");
    for (path, hash) in &docs {
        out.push_str(&format!("odd_snapshot={path}\t{hash}\n"));
    }
    Ok(VerbOutput::new(out, String::new()))
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn finish(
    cli: &Cli,
    repo: &Path,
    base: &str,
    start_file: &Path,
    slug: Option<&str>,
    want_pr: bool,
    clock: &dyn Clock,
) -> Result<VerbOutput, MedhaError> {
    let repo = resolve_repo(repo)?;
    let start_text = std::fs::read(start_file)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|_| {
            MedhaError::Usage(format!(
                "cannot read snapshot file: {}",
                start_file.display()
            ))
        })?;
    let ended = stamp(clock);
    let branch = branch_of(&repo);

    let (mut commits, mut stat_committed, mut stat_uncommitted) =
        (String::new(), String::new(), String::new());
    if git_output(&repo, &["rev-parse", "--verify", "-q", "HEAD"]).is_some() {
        let range = if base.is_empty() {
            "HEAD".to_owned()
        } else {
            format!("{base}..HEAD")
        };
        commits = git_output(&repo, &["rev-list", "--reverse", "--abbrev-commit", &range])
            .unwrap_or_default()
            .lines()
            .collect::<Vec<_>>()
            .join(",");
        let from = if base.is_empty() { EMPTY_TREE } else { base };
        stat_committed = shortstat(&repo, &["diff", "--shortstat", from, "HEAD"]);
        stat_uncommitted = shortstat(&repo, &["diff", "--shortstat", "HEAD"]);
    }

    let old: HashSet<&str> = start_text
        .lines()
        .filter_map(|line| line.strip_prefix("odd_snapshot="))
        .map(|line| line.trim_end_matches('\r'))
        .collect();
    let changed: Vec<String> = snapshot(&repo)
        .into_iter()
        .filter(|(path, hash)| !old.contains(format!("{path}\t{hash}").as_str()))
        .map(|(path, _)| path)
        .collect();

    // The document of the task goes first, even when it did not change.
    let mut ordered: Vec<String> = Vec::new();
    let own = slug
        .filter(|s| !s.is_empty())
        .map(|s| format!("odd/tasks/{s}.md"))
        .filter(|rel| repo.join(rel).is_file());
    if let Some(rel) = &own {
        ordered.push(rel.clone());
    }
    ordered.extend(
        changed
            .into_iter()
            .filter(|path| Some(path) != own.as_ref()),
    );

    let repo_text = repo.display().to_string();
    let links: Vec<String> = ordered
        .iter()
        .map(|rel| unc_link(&format!("{repo_text}/{rel}")))
        .collect();
    let pr = want_pr.then(|| pull_request(&repo, &branch));

    if cli.json {
        let commit_list: Vec<&str> = if commits.is_empty() {
            Vec::new()
        } else {
            commits.split(',').collect()
        };
        return Ok(VerbOutput::new(
            json_pretty(&json!({
                "branch": branch,
                "commits": commit_list,
                "diffstat_committed": stat_committed,
                "diffstat_uncommitted": stat_uncommitted,
                "ended": ended,
                "odd_docs": ordered,
                "pr": pr,
                "unc_links": links,
            })),
            String::new(),
        ));
    }
    let mut out = format!(
        "ended={ended}\nbranch={branch}\ncommits={commits}\ndiffstat_committed={stat_committed}\ndiffstat_uncommitted={stat_uncommitted}\n"
    );
    for rel in &ordered {
        out.push_str(&format!("odd_doc={rel}\n"));
    }
    for link in &links {
        out.push_str(&format!("unc_link={link}\n"));
    }
    if let Some(pr) = &pr {
        out.push_str(&format!("pr={pr}\n"));
    }
    Ok(VerbOutput::new(out, String::new()))
}
