use std::path::Path;
use std::process::{Command, Stdio};

use crate::error::MedhaError;

pub(super) fn run(dir: &Path, args: &[&str]) -> Result<String, MedhaError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|err| MedhaError::Failure(format!("cannot run git: {err}")))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let why = stderr.trim().lines().last().unwrap_or("git failed");
    Err(MedhaError::Failure(format!(
        "git {}: {why}",
        args.join(" ")
    )))
}

pub(super) fn succeeds(dir: &Path, args: &[&str]) -> bool {
    run(dir, args).is_ok()
}

pub(super) fn checked_out_at(repo: &Path, path: &Path, branch: &str) -> Result<bool, MedhaError> {
    let listing = run(repo, &["worktree", "list", "--porcelain"])?;
    let wanted = format!("branch refs/heads/{branch}");
    let mut at_path = false;
    for line in listing.lines() {
        if let Some(found) = line.strip_prefix("worktree ") {
            at_path = std::fs::canonicalize(found).is_ok_and(|found| found == path);
        } else if at_path && line == wanted {
            return Ok(true);
        }
    }
    Ok(false)
}
