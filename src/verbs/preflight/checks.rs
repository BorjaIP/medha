use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::config;
use crate::lock::{self, LockOptions};
use crate::verbs::start::baseline_timeout;
use crate::verbs::{Ran, git_output, run_with_timeout, shell};

const ENV_BASELINE: &str = "MEDHA_BASELINE";
const DEFAULT_BASELINE: &str = "bash tests/run.sh";

pub(super) fn tree_clean(repo: &Path) -> Result<(), String> {
    match git_output(repo, &["status", "--porcelain", "--untracked-files=normal"]) {
        None => Err(format!("git status failed in {}", repo.display())),
        Some(dirty) if !dirty.is_empty() => Err(format!("{} has changes: {dirty}", repo.display())),
        Some(_) => Ok(()),
    }
}

pub(super) fn forge_warning() -> Option<&'static str> {
    match Command::new("gh").args(["auth", "status"]).output() {
        Err(_) => Some(
            "no `gh` on PATH: `medha pr` and `land.transport: pr` are unavailable. Use `land.transport: push` or `none`, and have your reviewer write `.medha/review.json`.",
        ),
        Ok(out) if !out.status.success() => Some(
            "`gh` is installed but not authenticated: run `gh auth login` for `medha pr` and `land.transport: pr`.",
        ),
        Ok(_) => None,
    }
}

pub(super) fn run_command(line: &str, repo: &Path, timeout: Duration) -> Result<(), String> {
    let mut command = shell(line);
    command.current_dir(repo);
    match run_with_timeout(command, timeout, false) {
        Ran::Exited { code: 0, .. } => Ok(()),
        Ran::Exited { code, .. } => Err(format!("'{line}' exited {code}")),
        Ran::TimedOut => Err(format!("'{line}' timed out after {}s", timeout.as_secs())),
        Ran::SpawnFailed => Err(format!("'{line}' could not start")),
    }
}

pub(super) fn baseline(repo: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> Result<(), String> {
    let line = env(ENV_BASELINE)
        .filter(|value| !value.is_empty())
        .map_or_else(
            || DEFAULT_BASELINE.to_owned(),
            |value| value.to_string_lossy().into_owned(),
        );
    run_command(&line, repo, Duration::from_secs(baseline_timeout(env)))
}

pub(super) fn config_readable(
    config_path: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), String> {
    match config::read_config(config_path, env) {
        Ok(config) if config.default.is_some() => Ok(()),
        Ok(_) => Err(format!("{} has no vault: line", config_path.display())),
        Err(_) => Err(format!("cannot read {}", config_path.display())),
    }
}

pub(super) fn lock_free(
    project: &Path,
    wait: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
    allow_inherited: bool,
) -> Result<(), String> {
    let lock = lock::lock_path(project, env).map_err(|err| err.to_string())?;
    let grace = LockOptions::from_env(env, wait)
        .map_err(|err| err.to_string())?
        .grace_secs;
    let exists = std::fs::symlink_metadata(&lock).is_ok();
    if exists
        && lock::inspect(&lock, grace).is_none()
        && !(allow_inherited && lock::inherited(&lock, env))
    {
        let pid = std::fs::read_to_string(lock.join("pid"))
            .map_or_else(|_| "unknown".to_owned(), |text| text.trim().to_owned());
        return Err(format!("{} is held by pid {pid}", lock.display()));
    }
    Ok(())
}

pub(super) fn failed_round(project: &Path) -> Option<String> {
    let text = std::fs::read_to_string(project.join("loop.md")).ok()?;
    let line = text
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .rfind(|line| line.starts_with("**Round:**"))?;
    line.split(" · ")
        .any(|field| field == "e2e failed")
        .then(|| format!("the last round failed its e2e: {line}"))
}

pub(super) fn machine() -> String {
    Command::new("hostname")
        .arg("-s")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}
