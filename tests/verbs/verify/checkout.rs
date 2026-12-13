use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::{Out, Scratch, TestResult, collect, read};

use super::{board, running, verify};

fn git(dir: &Path, args: &[&str]) -> TestResult {
    let out = collect(
        Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null"),
    )?;
    assert_eq!(out.code, 0, "git {args:?}: {}", out.stderr);
    Ok(())
}

fn repo_that_passes(scratch: &Scratch) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let repo = scratch.root.join("main");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "one"])?;
    fs::write(repo.join("passed.txt"), "x")?;
    Ok(repo)
}

fn verify_in(
    scratch: &Scratch,
    repo: &Path,
    checkout: &Path,
) -> Result<Out, Box<dyn std::error::Error>> {
    verify_with(
        scratch,
        repo,
        &format!(
            "started 2026-12-10 09:00 \u{b7} checkout:{}",
            checkout.display()
        ),
    )
}

fn verify_with(
    scratch: &Scratch,
    repo: &Path,
    run: &str,
) -> Result<Out, Box<dyn std::error::Error>> {
    board(
        scratch,
        "test -f passed.txt",
        &running(&[&format!("**Run:** {run}")]),
    )?;
    let file = scratch.project_dir("atlas").join("project.md");
    let text = read(&file)?.replace(
        "status: active\n",
        &format!("status: active\nrepo: {}\n", repo.display()),
    );
    fs::write(file, text)?;
    verify(scratch, &[])
}

fn allow_outside(scratch: &Scratch) -> TestResult {
    let config = scratch.root.join("config").join("medha").join("config.md");
    let text = read(&config)?;
    fs::write(config, format!("{text}land.allow_outside: true\n"))?;
    Ok(())
}

#[test]
fn a_run_judges_its_own_checkout_not_the_project_one() -> TestResult {
    let scratch = Scratch::new("verify-checkout")?;
    let repo = repo_that_passes(&scratch)?;
    assert_eq!(verify_in(&scratch, &repo, &repo)?.code, 0);
    git(&repo, &["worktree", "add", "-q", "wt"])?;
    let out = verify_in(&scratch, &repo, &repo.join("wt"))?;
    assert_eq!(out.code, 5, "{}\n{}", out.stdout, out.stderr);
    Ok(())
}

#[test]
fn a_checkout_outside_the_repository_needs_the_config_to_allow_it() -> TestResult {
    let scratch = Scratch::new("verify-outside")?;
    let repo = repo_that_passes(&scratch)?;
    let outside = scratch.root.join("wt");
    fs::create_dir_all(&outside)?;
    git(&outside, &["init", "-q"])?;
    let out = verify_in(&scratch, &repo, &outside)?;
    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains(&format!(
            "checkout '{}' is outside the repository root",
            outside.display()
        )),
        "{}",
        out.stderr
    );
    assert!(
        !scratch.project_dir("atlas").join(".verify").exists(),
        "the command ran"
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, repo.join("link"))?;
        assert_eq!(verify_in(&scratch, &repo, &repo.join("link"))?.code, 6);
    }

    allow_outside(&scratch)?;
    assert_eq!(verify_in(&scratch, &repo, &outside)?.code, 5);
    Ok(())
}

#[test]
fn a_registered_worktree_outside_the_root_is_the_repositorys_own_choice() -> TestResult {
    let scratch = Scratch::new("verify-worktree")?;
    let repo = repo_that_passes(&scratch)?;
    git(&repo, &["worktree", "add", "-q", "../wt"])?;
    let out = verify_in(&scratch, &repo, &scratch.root.join("wt"))?;
    assert_eq!(out.code, 5, "{}\n{}", out.stdout, out.stderr);
    Ok(())
}

#[test]
fn a_checkout_that_is_missing_relative_or_not_a_work_tree_is_refused() -> TestResult {
    let scratch = Scratch::new("verify-no-tree")?;
    let repo = repo_that_passes(&scratch)?;
    allow_outside(&scratch)?;
    let plain = scratch.root.join("plain");
    fs::create_dir_all(&plain)?;
    for (path, why) in [
        (plain, "is not a git work tree"),
        (repo.join(".git"), "is not a git work tree"),
        (repo.join("gone"), "is not an absolute path that exists"),
        (PathBuf::from("main"), "is not an absolute path that exists"),
    ] {
        let out = verify_in(&scratch, &repo, &path)?;
        assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
        let want = format!("checkout '{}' {why}", path.display());
        assert!(out.stderr.contains(&want), "{}", out.stderr);
    }
    Ok(())
}

fn on_branch(
    scratch: &Scratch,
    repo: &Path,
    branch: &str,
) -> Result<Out, Box<dyn std::error::Error>> {
    verify_with(
        scratch,
        repo,
        &format!(
            "started 2026-12-10 09:00 \u{b7} branch {branch} \u{b7} checkout:{}",
            repo.display()
        ),
    )
}

#[test]
fn a_checkout_on_another_branch_than_the_run_names_is_refused() -> TestResult {
    let scratch = Scratch::new("verify-branch")?;
    let repo = repo_that_passes(&scratch)?;
    git(&repo, &["branch", "task/x"])?;
    let out = on_branch(&scratch, &repo, "task/x")?;
    assert_eq!(out.code, 6, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("is on main, not on task/x"),
        "{}",
        out.stderr
    );
    assert!(
        !scratch.project_dir("atlas").join(".verify").exists(),
        "the command ran"
    );
    git(&repo, &["checkout", "-q", "task/x"])?;
    assert_eq!(on_branch(&scratch, &repo, "task/x")?.code, 0);
    Ok(())
}

#[test]
fn a_branch_that_no_longer_exists_falls_back_and_says_so() -> TestResult {
    let scratch = Scratch::new("verify-branch-gone")?;
    let repo = repo_that_passes(&scratch)?;
    let out = on_branch(&scratch, &repo, "task/gone")?;
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("branch task/gone no longer exists"),
        "{}",
        out.stderr
    );
    Ok(())
}
