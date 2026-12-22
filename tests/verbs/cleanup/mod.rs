use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::{Scratch, TestResult, note, task};

mod checkout;
mod evidence;

fn git(dir: &Path, args: &[&str]) -> Result<(), Box<dyn Error>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()?;
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(())
}

fn repository(scratch: &Scratch) -> Result<PathBuf, Box<dyn Error>> {
    let dir = scratch.root.join("repo");
    fs::create_dir_all(&dir)?;
    git(&dir, &["init", "-q"])?;
    fs::write(dir.join("a.txt"), "a\n")?;
    git(&dir, &["add", "-A"])?;
    git(
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "one",
        ],
    )?;
    Ok(dir)
}

fn worktree(repo: &Path, path: &Path) -> Result<(), Box<dyn Error>> {
    git(
        repo,
        &[
            "worktree",
            "add",
            "--detach",
            "--quiet",
            &path.display().to_string(),
            "HEAD",
        ],
    )
}

fn board(path: &Path, status: &str) -> String {
    let fields = format!("owner::agent status::{status} priority::high type::chore slug::one");
    let tree = format!("**Worktree:** {}", path.display());
    task(
        &fields,
        &["**Title:** One", "**Trace:** abc1234", tree.as_str()],
    )
}

#[test]
fn the_clean_worktree_of_a_done_task_is_removed() -> TestResult {
    let scratch = Scratch::new("cleanup-removed")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    scratch.project("atlas", &note("atlas", "", &board(&tree, "done")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout, format!("removed {}\n", tree.display()));
    assert!(!tree.exists(), "the worktree is still there");
    let list = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["worktree", "list"])
        .output()?;
    assert!(!String::from_utf8_lossy(&list.stdout).contains(&tree.display().to_string()));
    Ok(())
}

#[test]
fn a_dirty_worktree_is_refused_and_kept() -> TestResult {
    let scratch = Scratch::new("cleanup-dirty")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    fs::write(tree.join("left.txt"), "wip\n")?;
    scratch.project("atlas", &note("atlas", "", &board(&tree, "review")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("refused {}: uncommitted changes\n", tree.display())
    );
    assert!(tree.exists(), "a dirty worktree was removed");
    Ok(())
}

#[test]
fn a_dry_run_lists_the_worktree_and_removes_nothing() -> TestResult {
    let scratch = Scratch::new("cleanup-dry")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    scratch.project("atlas", &note("atlas", "", &board(&tree, "done")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas", "--dry-run"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("would remove {}: task done\n", tree.display())
    );
    assert!(tree.exists(), "the dry run removed the worktree");
    Ok(())
}

#[test]
fn each_removal_is_reported_on_its_own_line() -> TestResult {
    let scratch = Scratch::new("cleanup-report")?;
    let repo = repository(&scratch)?;
    let (one, two) = (scratch.root.join("one"), scratch.root.join("two"));
    worktree(&repo, &one)?;
    worktree(&repo, &two)?;
    let tasks = format!(
        "{}{}",
        board(&one, "done"),
        board(&two, "done").replace("slug::one", "slug::two")
    );
    scratch.project("atlas", &note("atlas", "", &tasks))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("removed {}\nremoved {}\n", one.display(), two.display())
    );
    Ok(())
}

#[test]
fn a_note_that_cannot_be_read_stops_the_run_before_any_removal() -> TestResult {
    let scratch = Scratch::new("cleanup-unreadable")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    scratch.project("atlas", &note("atlas", "", &board(&tree, "done")))?;
    scratch.project("zeta", "torn\0note")?;

    let out = scratch.run(&["cleanup"])?;
    assert_ne!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(tree.exists(), "a worktree was removed and not reported");
    Ok(())
}

#[test]
fn a_worktree_git_cannot_read_is_refused_and_kept() -> TestResult {
    let scratch = Scratch::new("cleanup-leftover")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    fs::remove_dir_all(&repo)?;
    fs::write(tree.join("left.txt"), "wip\n")?;
    scratch.project("atlas", &note("atlas", "", &board(&tree, "done")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("refused {}: git status failed\n", tree.display())
    );
    assert_eq!(fs::read_to_string(tree.join("left.txt"))?, "wip\n");
    Ok(())
}

#[test]
fn the_clean_worktree_of_an_open_task_is_left_alone() -> TestResult {
    let scratch = Scratch::new("cleanup-open")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    scratch.project("atlas", &note("atlas", "", &board(&tree, "backlog")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout, "");
    assert!(tree.exists(), "a backlog task's worktree was removed");
    Ok(())
}

#[test]
fn a_directory_that_is_no_worktree_is_refused() -> TestResult {
    let scratch = Scratch::new("cleanup-nogit")?;
    let plain = scratch.root.join("plain");
    fs::create_dir_all(&plain)?;
    fs::write(plain.join("note.txt"), "x\n")?;
    scratch.project("atlas", &note("atlas", "", &board(&plain, "done")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("refused {}: git status failed\n", plain.display())
    );
    assert!(plain.exists(), "a directory with no .git was removed");
    Ok(())
}

#[test]
fn a_repository_checkout_is_not_removed_as_a_worktree() -> TestResult {
    let scratch = Scratch::new("cleanup-checkout")?;
    let repo = repository(&scratch)?;
    scratch.project("atlas", &note("atlas", "", &board(&repo, "done")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("refused {}: not a linked worktree\n", repo.display())
    );
    assert!(repo.exists(), "a checkout was removed");
    Ok(())
}

#[test]
fn a_checkout_git_cannot_read_is_refused_and_kept() -> TestResult {
    let scratch = Scratch::new("cleanup-damaged")?;
    let repo = repository(&scratch)?;
    fs::remove_file(repo.join(".git").join("HEAD"))?;
    scratch.project("atlas", &note("atlas", "", &board(&repo, "done")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("refused {}: git status failed\n", repo.display())
    );
    assert_eq!(fs::read_to_string(repo.join("a.txt"))?, "a\n");
    assert!(repo.join(".git").is_dir(), "the repository was removed");
    Ok(())
}

#[test]
fn a_worktree_recorded_only_in_archived_md_is_removed() -> TestResult {
    let scratch = Scratch::new("cleanup-archived")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    scratch.project("atlas", &note("atlas", "", ""))?;
    fs::write(
        scratch.project_dir("atlas").join("archived.md"),
        format!("# Tasks archived\n\n## one\n\n{}", board(&tree, "done")),
    )?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout, format!("removed {}\n", tree.display()));
    assert!(!tree.exists(), "the archived worktree is still there");
    Ok(())
}

#[test]
fn a_dirty_worktree_in_archived_md_is_refused() -> TestResult {
    let scratch = Scratch::new("cleanup-archived-dirty")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    fs::write(tree.join("left-behind.txt"), "wip\n")?;
    scratch.project("atlas", &note("atlas", "", ""))?;
    fs::write(
        scratch.project_dir("atlas").join("archived.md"),
        format!("# Tasks archived\n\n## one\n\n{}", board(&tree, "done")),
    )?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("refused {}: uncommitted changes\n", tree.display())
    );
    assert!(tree.exists(), "a dirty archived worktree was removed");
    Ok(())
}
