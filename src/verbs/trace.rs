mod documents;

use documents::Documents;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::json;

use crate::cli::{Cli, TraceAction};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::verbs::{Ran, VerbOutput, git_output, run_with_timeout, stamp};

const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbf2158";
const GH_TIMEOUT: Duration = Duration::from_secs(15);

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

fn shortstat(repo: &Path, args: &[&str]) -> String {
    git_output(repo, args)
        .unwrap_or_default()
        .trim_start_matches(' ')
        .to_owned()
}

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

pub fn run(
    cli: &Cli,
    action: &TraceAction,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let repo = resolve_repo(match action {
        TraceAction::Start { repo } | TraceAction::Finish { repo, .. } => repo,
    })?;
    let docs = Documents::read(&repo, env)?;
    match action {
        TraceAction::Start { .. } => Ok(start(cli, &repo, clock, &docs)),
        TraceAction::Finish {
            repo: _,
            base_sha,
            start_output_file,
            slug,
            pr,
        } => finish(
            cli,
            &repo,
            base_sha,
            start_output_file,
            slug.as_deref(),
            *pr,
            clock,
            &docs,
        ),
    }
}

fn start(cli: &Cli, repo: &Path, clock: &dyn Clock, docs: &Documents) -> VerbOutput {
    let branch = branch_of(repo);
    let base = git_output(repo, &["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    let started = stamp(clock);
    let repo_text = repo.display().to_string();

    if cli.json {
        let snapshots: Vec<_> = docs
            .snapshots
            .iter()
            .map(|(path, hash)| json!({"hash": hash, "path": path}))
            .collect();
        return docs.json(json!({
            "base": base,
            "branch": branch,
            "doc_snapshots": snapshots,
            "repo": repo_text,
            "started": started,
        }));
    }
    let mut out = format!("repo={repo_text}\nbranch={branch}\nbase={base}\nstarted={started}\n");
    for (path, hash) in &docs.snapshots {
        docs.field(&mut out, "doc_snapshot", &format!("{path}\t{hash}"));
    }
    docs.output(out)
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
    docs: &Documents,
) -> Result<VerbOutput, MedhaError> {
    let start_text = std::fs::read(start_file)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|_| {
            MedhaError::Usage(format!(
                "cannot read snapshot file: {}",
                start_file.display()
            ))
        })?;
    let ended = stamp(clock);
    let branch = branch_of(repo);

    let (mut commits, mut stat_committed, mut stat_uncommitted) =
        (String::new(), String::new(), String::new());
    if git_output(repo, &["rev-parse", "--verify", "-q", "HEAD"]).is_some() {
        let range = if base.is_empty() {
            "HEAD".to_owned()
        } else {
            format!("{base}..HEAD")
        };
        commits = git_output(repo, &["rev-list", "--reverse", "--abbrev-commit", &range])
            .unwrap_or_default()
            .lines()
            .collect::<Vec<_>>()
            .join(",");
        let from = if base.is_empty() { EMPTY_TREE } else { base };
        stat_committed = shortstat(repo, &["diff", "--shortstat", from, "HEAD"]);
        stat_uncommitted = shortstat(repo, &["diff", "--shortstat", "HEAD"]);
    }

    let old: HashSet<&str> = start_text
        .lines()
        .filter_map(|line| {
            line.strip_prefix("doc_snapshot=")
                .or_else(|| line.strip_prefix("odd_snapshot="))
        })
        .map(|line| line.trim_end_matches('\r'))
        .collect();
    let own = slug.map(|s| format!("{s}.md"));
    let mut ordered = Vec::new();
    for (path, hash) in &docs.snapshots {
        if own.as_deref() == path.rsplit('/').next() {
            ordered.insert(0, path.as_str());
        } else if !old.contains(format!("{path}\t{hash}").as_str()) {
            ordered.push(path.as_str());
        }
    }

    let repo_text = repo.display().to_string();
    let links: Vec<String> = ordered
        .iter()
        .map(|rel| unc_link(&format!("{repo_text}/{rel}")))
        .collect();
    let pr = want_pr.then(|| pull_request(repo, &branch));

    if cli.json {
        let commit_list: Vec<&str> = if commits.is_empty() {
            Vec::new()
        } else {
            commits.split(',').collect()
        };
        return Ok(docs.json(json!({
            "branch": branch,
            "commits": commit_list,
            "diffstat_committed": stat_committed,
            "diffstat_uncommitted": stat_uncommitted,
            "ended": ended,
            "docs": ordered,
            "pr": pr,
            "unc_links": links,
        })));
    }
    let mut out = format!(
        "ended={ended}\nbranch={branch}\ncommits={commits}\ndiffstat_committed={stat_committed}\ndiffstat_uncommitted={stat_uncommitted}\n"
    );
    for rel in &ordered {
        docs.field(&mut out, "doc", rel);
    }
    for link in &links {
        out.push_str(&format!("unc_link={link}\n"));
    }
    if let Some(pr) = &pr {
        out.push_str(&format!("pr={pr}\n"));
    }
    Ok(docs.output(out))
}
