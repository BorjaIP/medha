use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::{Out, Scratch, collect, note, task};

mod accept;
mod back;
mod digest;
mod land;
mod listing;
mod merged;
mod modes;
mod rebase;

pub(super) const LESSON: &str = "Read the evidence before closing.";

pub(super) fn review(slug: &str, blocks: &[&str]) -> String {
    let mut all: Vec<&str> = blocks.to_vec();
    // a red baseline: without one the task proves nothing and cannot land (-50)
    if !blocks
        .iter()
        .any(|block| block.starts_with("**Baseline:**"))
    {
        all.push("**Baseline:** red · exit 1 · no-git · 2026-12-09 09:00 · `false`");
    }
    task(
        &format!("owner::agent status::review priority::low type::chore slug::{slug}"),
        &all,
    )
}

pub(super) fn board(
    scratch: &Scratch,
    repo: &str,
    tasks: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    scratch.project("atlas", &note("atlas", repo, tasks))
}

pub(super) fn git(repo: &Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let out = collect(
        Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null"),
    )?;
    assert_eq!(out.code, 0, "git {args:?}: {}", out.stderr);
    Ok(out.stdout.trim().to_owned())
}

pub(super) fn commit(repo: &Path, text: &str) -> Result<String, Box<dyn std::error::Error>> {
    fs::write(repo.join("a.txt"), text)?;
    git(repo, &["add", "-A"])?;
    git(repo, &["commit", "-q", "-m", text])?;
    git(repo, &["rev-parse", "--short", "HEAD"])
}

pub(super) fn repo_on_a_branch(
    scratch: &Scratch,
) -> Result<(PathBuf, String, String), Box<dyn std::error::Error>> {
    let repo = scratch.root.join("work");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "trunk"])?;
    let base = commit(&repo, "one\n")?;
    git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"])?;
    git(&repo, &["checkout", "-q", "-b", "feat"])?;
    let head = commit(&repo, "two\n")?;
    Ok((repo, base, head))
}

fn repo_with_remote(
    scratch: &Scratch,
) -> Result<(PathBuf, String, String), Box<dyn std::error::Error>> {
    let remote = scratch.root.join("origin.git");
    git(
        &scratch.root,
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            remote.to_str().ok_or("remote path")?,
        ],
    )?;
    let repo = scratch.root.join("work");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    let base = commit(&repo, "one\n")?;
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            remote.to_str().ok_or("remote path")?,
        ],
    )?;
    git(&repo, &["push", "-q", "-u", "origin", "main"])?;
    git(&repo, &["checkout", "-q", "-b", "feat"])?;
    let head = commit(&repo, "two\n")?;
    Ok((repo, base, head))
}

#[cfg(unix)]
pub(super) fn fake_gh_answers(
    dir: &Path,
    answers: &[(u64, &str)],
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(dir)?;
    let mut arms = String::new();
    for (number, body) in answers {
        fs::write(dir.join(format!("{number}.json")), body)?;
        arms.push_str(&format!(
            "  {number}) cat \"$(dirname \"$0\")/{number}.json\" ;;\n"
        ));
    }
    let script = dir.join("gh");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$3\" in\n{arms}  *) echo \"no pull request\" >&2; exit 1 ;;\nesac\n"
        ),
    )?;
    let mut mode = fs::metadata(&script)?.permissions();
    mode.set_mode(0o755);
    fs::set_permissions(&script, mode)?;
    Ok(dir.to_path_buf())
}

#[cfg(unix)]
pub(super) fn run_with_path(
    scratch: &Scratch,
    bin: &Path,
    args: &[&str],
) -> Result<Out, Box<dyn std::error::Error>> {
    let path = std::env::var("PATH").unwrap_or_default();
    let mut cmd = scratch.cmd(args);
    cmd.env("PATH", format!("{}:{path}", bin.display()));
    collect(&mut cmd)
}
