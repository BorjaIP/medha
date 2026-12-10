use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::cli::{Cli, RoundArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::lock::{self, LockOptions};
use crate::verbs::start::baseline_timeout;
use crate::verbs::{
    self, Ran, VerbOutput, commit, dir_of, one_line, read_snapshot, run_dir, run_with_timeout,
    shell,
};

struct Plan {
    project_dir: PathBuf,
    loop_md: PathBuf,
    repo: PathBuf,
    round_branch: String,
    loop_text: String,
}

fn last_line(text: &str) -> Option<&str> {
    text.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
}

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("cannot run git: {err}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let why = last_line(&stderr)
        .or_else(|| last_line(&stdout))
        .unwrap_or("git failed");
    Err(why.to_owned())
}

fn ref_exists(repo: &Path, name: &str) -> bool {
    verbs::git_output(repo, &["rev-parse", "--verify", "--quiet", name]).is_some()
}

fn merge(repo: &Path, branch: &str) -> Result<(), String> {
    let mut args: Vec<&str> = Vec::new();
    if verbs::git_output(repo, &["config", "user.email"])
        .filter(|value| !value.is_empty())
        .is_none()
    {
        args.extend([
            "-c",
            "user.name=medha",
            "-c",
            "user.email=medha@localhost",
            "-c",
            "commit.gpgsign=false",
        ]);
    }
    args.extend(["merge", "--no-ff", "--no-edit", branch]);
    git(repo, &args).map(|_| ())
}

fn checkout(repo: &Path, branch: &str, base: &str) -> Result<(), String> {
    if ref_exists(repo, &format!("refs/heads/{branch}")) {
        git(repo, &["checkout", branch]).map(|_| ())
    } else {
        git(repo, &["checkout", "-b", branch, base]).map(|_| ())
    }
}

fn run_line(line: &str, dir: &Path, timeout: Duration) -> (i32, String) {
    let mut command = shell(line);
    command.current_dir(dir);
    match run_with_timeout(command, timeout, true) {
        Ran::Exited { code, stdout } => {
            let last = last_line(&stdout).unwrap_or("").to_owned();
            (code, last)
        }
        Ran::TimedOut => (124, format!("timed out after {}s", timeout.as_secs())),
        Ran::SpawnFailed => (1, "could not start".to_owned()),
    }
}

fn kpi_value(loop_text: &str, repo: &Path, timeout: Duration) -> String {
    let Some(command) = verbs::kpi_command(loop_text) else {
        return "not declared".to_owned();
    };
    let (_, last) = run_line(&command, repo, timeout);
    let value = if last.is_empty() { "unknown" } else { &last };
    format!("{value} ({command})")
}

fn branches_label(branches: &[String]) -> String {
    if branches.is_empty() {
        "none".to_owned()
    } else {
        branches.join(",")
    }
}

fn upsert_round(text: &str, line: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(text.len() + line.len() + 2);
    let mut placed = false;
    let mut closed = false;
    for (index, part) in text.split_inclusive('\n').enumerate() {
        let segment = part.strip_suffix('\n').unwrap_or(part);
        let body = segment.strip_suffix('\r').unwrap_or(segment);
        if index > 0 && body.trim_end_matches([' ', '\t']) == "---" {
            closed = true;
        }
        if closed && body.starts_with("**Round:**") {
            if !placed {
                out.push_str(line);
                out.push_str(eol);
                placed = true;
            }
            continue;
        }
        out.push_str(part);
    }
    if !placed {
        if !out.is_empty() {
            if !out.ends_with('\n') {
                out.push_str(eol);
            }
            if !out.ends_with(&format!("{eol}{eol}")) {
                out.push_str(eol);
            }
        }
        out.push_str(line);
        out.push_str(eol);
    }
    out
}

fn resolve_project(
    cli: &Cli,
    project: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(PathBuf, Document), MedhaError> {
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let note = verbs::find_project_in_vault(&vault, project)?;
    let project_dir = dir_of(&note);
    let doc = Document::read_file(&note)?;
    Ok((project_dir, doc))
}

fn plan(
    cli: &Cli,
    args: &RoundArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Plan, MedhaError> {
    let (project_dir, doc) = resolve_project(cli, &args.project, env)?;
    let repo = run_dir(&project_dir, &doc);
    let repo = std::fs::canonicalize(&repo).unwrap_or(repo);
    if !repo.is_dir() {
        return Err(MedhaError::Contract(format!(
            "the repository of {} does not exist: {}",
            args.project,
            repo.display()
        )));
    }
    let loop_md = project_dir.join("loop.md");
    if !loop_md.is_file() {
        return Err(MedhaError::Contract(format!(
            "no loop.md in {}",
            project_dir.display()
        )));
    }
    let loop_text = std::fs::read_to_string(&loop_md)
        .map_err(|err| MedhaError::Contract(format!("cannot read {}: {err}", loop_md.display())))?;
    let round_branch = format!("round/{}", clock.now().format("%Y-%m-%d"));
    Ok(Plan {
        project_dir,
        loop_md,
        repo,
        round_branch,
        loop_text,
    })
}

fn refuse(plan: &Plan, args: &RoundArgs) -> Result<(), MedhaError> {
    let dirty = git(
        &plan.repo,
        &["status", "--porcelain", "--untracked-files=normal"],
    )
    .map_err(|why| MedhaError::Contract(format!("{}: {why}", plan.repo.display())))?;
    if !dirty.is_empty() {
        return Err(MedhaError::Contract(format!(
            "{}: the worktree is not clean: {}",
            plan.repo.display(),
            one_line(&dirty, false)
        )));
    }
    if !ref_exists(&plan.repo, "origin/main") {
        return Err(MedhaError::Contract(format!(
            "{}: origin/main does not exist (unborn or not fetched)",
            plan.repo.display()
        )));
    }
    for branch in &args.branch {
        if !ref_exists(&plan.repo, branch) {
            return Err(MedhaError::Contract(format!(
                "{}: branch '{branch}' does not exist",
                plan.repo.display()
            )));
        }
    }
    Ok(())
}

fn dry_run(plan: &Plan, args: &RoundArgs, e2e: &str) -> VerbOutput {
    let mut out = format!("round {} from origin/main\n", plan.round_branch);
    for branch in &args.branch {
        out.push_str(&format!("merge {branch}\n"));
    }
    out.push_str(&format!("e2e {e2e}\n"));
    match verbs::kpi_command(&plan.loop_text) {
        Some(command) => out.push_str(&format!("kpi {command}\n")),
        None => out.push_str("kpi not declared\n"),
    }
    VerbOutput::new(out, String::new())
}

#[allow(clippy::too_many_lines)]
pub fn run(
    cli: &Cli,
    args: &RoundArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let e2e = one_line(&args.e2e, false);
    if e2e.is_empty() {
        return Err(MedhaError::Usage("--e2e needs a command".to_owned()));
    }
    let plan = plan(cli, args, clock, env)?;
    refuse(&plan, args)?;
    if args.dry_run {
        return Ok(dry_run(&plan, args, &e2e));
    }

    checkout(&plan.repo, &plan.round_branch, "origin/main").map_err(|why| {
        MedhaError::Contract(format!(
            "{}: cannot use {}: {why}",
            plan.repo.display(),
            plan.round_branch
        ))
    })?;
    for branch in &args.branch {
        merge(&plan.repo, branch).map_err(|why| {
            MedhaError::Verification(format!(
                "{}: merge of {branch} failed: {why}",
                plan.repo.display()
            ))
        })?;
    }

    let sha = verbs::git_output(&plan.repo, &["rev-parse", "HEAD"])
        .unwrap_or_else(|| "unknown".to_owned());
    let timeout = Duration::from_secs(baseline_timeout(env));
    let (code, last) = run_line(&e2e, &plan.repo, timeout);
    let ok = code == 0;
    let kpi = kpi_value(&plan.loop_text, &plan.repo, timeout);
    let outcome = if ok { "ok" } else { "failed" };
    let date = clock.now().format("%Y-%m-%d").to_string();
    let stamp = format!(
        "**Round:** {date} · e2e {outcome} · exit {code} · kpi {kpi} · commit {sha} · branches {}",
        branches_label(&args.branch)
    );

    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let guard = lock::acquire_with(&plan.project_dir, &options, env)?;
    let before = read_snapshot(&plan.loop_md)?;
    let original = String::from_utf8_lossy(&before).into_owned();
    let after = upsert_round(&original, &stamp);
    if after != original {
        commit(&plan.loop_md, after.as_bytes(), Some(&before))?;
    }
    drop(guard);

    let stdout = format!(
        "round {} · e2e {outcome} · exit {code} · kpi {kpi} · commit {sha}\n",
        plan.round_branch
    );
    let stderr = if ok {
        String::new()
    } else if last.is_empty() {
        format!("medha: e2e failed with exit {code}\n")
    } else {
        format!("medha: e2e failed with exit {code}: {last}\n")
    };
    Ok(VerbOutput {
        stdout,
        stderr,
        exit_code: if ok { 0 } else { 5 },
    })
}
