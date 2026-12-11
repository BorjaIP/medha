use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{git, repository, worktree};
use crate::common::{Out, Scratch, TestResult, collect, note, task};

/// A task that names its tree only as the `checkout:` of its run, as `medha start` writes it.
fn ran_in(path: &Path, status: &str) -> String {
    let fields = format!("owner::agent status::{status} priority::high type::chore slug::one");
    let run = format!(
        "**Run:** started 2026-12-11 23:36 \u{b7} harness:claude-code \u{b7} checkout:{} \u{b7} attempt:1",
        path.display()
    );
    task(&fields, &["**Title:** One", run.as_str()])
}

#[test]
fn the_checkout_of_a_done_run_is_removed() -> TestResult {
    let scratch = Scratch::new("cleanup-run")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    scratch.project("atlas", &note("atlas", "", &ran_in(&tree, "done")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout, format!("removed {}\n", tree.display()));
    assert!(!tree.exists(), "the worktree is still there");
    Ok(())
}

#[test]
fn a_dry_run_lists_the_checkout_with_its_reason_and_keeps_it() -> TestResult {
    let scratch = Scratch::new("cleanup-run-dry")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    scratch.project("atlas", &note("atlas", "", &ran_in(&tree, "done")))?;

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
fn a_dirty_checkout_is_refused_with_its_path() -> TestResult {
    let scratch = Scratch::new("cleanup-run-dirty")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    fs::write(tree.join("left.txt"), "wip\n")?;
    scratch.project("atlas", &note("atlas", "", &ran_in(&tree, "done")))?;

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
fn a_checkout_that_is_no_registered_worktree_is_refused() -> TestResult {
    let scratch = Scratch::new("cleanup-run-unregistered")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    let inside = tree.join("sub");
    fs::create_dir_all(&inside)?;
    scratch.project("atlas", &note("atlas", "", &ran_in(&inside, "done")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("refused {}: not a registered worktree\n", inside.display())
    );
    assert!(inside.exists(), "a directory inside a worktree was removed");
    Ok(())
}

fn isolated(scratch: &Scratch, gh: Option<&str>) -> Result<PathBuf, Box<dyn Error>> {
    let bin = scratch.root.join("bin");
    fs::create_dir_all(&bin)?;
    for name in ["git", "gh"] {
        let _ = fs::remove_file(bin.join(name));
    }
    let real_git = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v git"])
            .output()?
            .stdout,
    )?;
    std::os::unix::fs::symlink(real_git.trim(), bin.join("git"))?;
    if let Some(answer) = gh {
        let shim = bin.join("gh");
        fs::write(&shim, format!("#!/bin/sh\nprintf '%s\\n' '{answer}'\n"))?;
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755))?;
    }
    Ok(bin)
}

fn cleanup(scratch: &Scratch, bin: &Path, args: &[&str]) -> Result<Out, Box<dyn Error>> {
    let mut full = vec!["cleanup", "--project", "atlas"];
    full.extend_from_slice(args);
    collect(scratch.cmd(&full).env("PATH", bin))
}

fn review_tree(scratch: &Scratch, gh: Option<&str>) -> Result<(PathBuf, PathBuf), Box<dyn Error>> {
    let repo = repository(scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    git(&tree, &["switch", "-q", "-c", "feat/one"])?;
    let bin = isolated(scratch, gh)?;
    Ok((tree, bin))
}

#[test]
fn a_review_checkout_is_kept_when_gh_is_not_available() -> TestResult {
    let scratch = Scratch::new("cleanup-run-nogh")?;
    let (tree, bin) = review_tree(&scratch, None)?;
    scratch.project("atlas", &note("atlas", "", &ran_in(&tree, "review")))?;

    let out = cleanup(&scratch, &bin, &[])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!(
            "refused {}: in review and gh is not available\n",
            tree.display()
        )
    );
    assert!(tree.exists(), "a review worktree was removed without gh");
    Ok(())
}

#[test]
fn a_review_checkout_with_no_open_pull_request_is_removed() -> TestResult {
    let scratch = Scratch::new("cleanup-run-nopr")?;
    let (tree, bin) = review_tree(&scratch, Some("0"))?;
    scratch.project("atlas", &note("atlas", "", &ran_in(&tree, "review")))?;

    let dry = cleanup(&scratch, &bin, &["--dry-run"])?;
    assert_eq!(dry.code, 0, "{}{}", dry.stdout, dry.stderr);
    assert_eq!(
        dry.stdout,
        format!(
            "would remove {}: no open pull request for feat/one\n",
            tree.display()
        )
    );
    let out = cleanup(&scratch, &bin, &[])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout, format!("removed {}\n", tree.display()));
    assert!(
        !tree.exists(),
        "a review worktree with no pull request survived"
    );
    Ok(())
}

#[test]
fn a_review_checkout_with_an_open_pull_request_is_refused() -> TestResult {
    let scratch = Scratch::new("cleanup-run-openpr")?;
    let (tree, bin) = review_tree(&scratch, Some("1"))?;
    scratch.project("atlas", &note("atlas", "", &ran_in(&tree, "review")))?;

    let out = cleanup(&scratch, &bin, &[])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!(
            "refused {}: feat/one still has an open pull request\n",
            tree.display()
        )
    );
    assert!(
        tree.exists(),
        "a worktree with an open pull request was removed"
    );
    Ok(())
}

#[test]
fn a_review_checkout_on_a_detached_head_is_refused() -> TestResult {
    let scratch = Scratch::new("cleanup-run-detached")?;
    let tree = scratch.root.join("tree");
    worktree(&repository(&scratch)?, &tree)?;
    let bin = isolated(&scratch, Some("0"))?;
    scratch.project("atlas", &note("atlas", "", &ran_in(&tree, "review")))?;

    let out = cleanup(&scratch, &bin, &[])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("refused {}: in review on a detached HEAD\n", tree.display())
    );
    assert!(tree.exists(), "a detached review worktree was removed");
    Ok(())
}

#[test]
fn a_checkout_a_done_and_a_review_task_share_still_runs_the_pull_request_check() -> TestResult {
    let scratch = Scratch::new("cleanup-run-done-review")?;
    let (tree, bin) = review_tree(&scratch, Some("1"))?;
    let tasks = format!(
        "{}{}",
        ran_in(&tree, "done"),
        ran_in(&tree, "review").replace("slug::one", "slug::two")
    );
    scratch.project("atlas", &note("atlas", "", &tasks))?;

    let refused = cleanup(&scratch, &bin, &[])?;
    assert_eq!(refused.code, 1, "{}{}", refused.stdout, refused.stderr);
    assert_eq!(
        refused.stdout,
        format!(
            "refused {}: feat/one still has an open pull request\n",
            tree.display()
        )
    );
    assert!(
        tree.exists(),
        "a done task erased a review task's pull request check"
    );

    let bin = isolated(&scratch, Some("0"))?;
    let out = cleanup(&scratch, &bin, &[])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout, format!("removed {}\n", tree.display()));
    assert!(
        !tree.exists(),
        "a review worktree with no pull request survived"
    );
    Ok(())
}

#[test]
fn the_main_checkout_a_run_names_is_left_alone() -> TestResult {
    let scratch = Scratch::new("cleanup-run-main")?;
    let repo = repository(&scratch)?;
    scratch.project("atlas", &note("atlas", "", &ran_in(&repo, "done")))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout, "");
    assert!(repo.join("a.txt").exists(), "the main checkout was touched");
    Ok(())
}

#[test]
fn the_main_checkout_an_open_task_also_names_is_left_alone() -> TestResult {
    let scratch = Scratch::new("cleanup-run-main-open")?;
    let repo = repository(&scratch)?;
    let tasks = format!(
        "{}{}",
        ran_in(&repo, "done"),
        ran_in(&repo, "in-progress").replace("slug::one", "slug::two")
    );
    scratch.project("atlas", &note("atlas", "", &tasks))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout, "");
    assert!(repo.join("a.txt").exists(), "the main checkout was touched");
    Ok(())
}

#[test]
fn a_checkout_an_open_task_still_names_is_refused() -> TestResult {
    let scratch = Scratch::new("cleanup-run-shared")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    let tasks = format!(
        "{}{}",
        ran_in(&tree, "done"),
        ran_in(&tree, "in-progress").replace("slug::one", "slug::two")
    );
    scratch.project("atlas", &note("atlas", "", &tasks))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout,
        format!("refused {}: an open task still names it\n", tree.display())
    );
    assert!(tree.exists(), "a tree an open task runs in was removed");
    Ok(())
}
