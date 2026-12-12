use std::path::Path;
use std::process::{Command, Stdio};

use crate::verbs;

use super::last_line;

pub(super) fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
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

pub(super) fn ref_exists(repo: &Path, name: &str) -> bool {
    verbs::git_output(repo, &["rev-parse", "--verify", "--quiet", name]).is_some()
}

pub(super) fn merge(repo: &Path, branch: &str) -> Result<(), String> {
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

pub(super) fn checkout(repo: &Path, branch: &str, base: &str) -> Result<(), String> {
    if ref_exists(repo, &format!("refs/heads/{branch}")) {
        git(repo, &["checkout", branch]).map(|_| ())
    } else {
        git(repo, &["checkout", "-b", branch, base]).map(|_| ())
    }
}
