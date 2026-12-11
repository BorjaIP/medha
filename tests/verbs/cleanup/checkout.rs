use std::fs;
use std::path::Path;
use std::process::Command;

use super::{git, repository, worktree};
use crate::common::{Scratch, TestResult, collect, note, task};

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

#[test]
fn a_review_checkout_is_kept_when_gh_is_not_available() -> TestResult {
    let scratch = Scratch::new("cleanup-run-nogh")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    git(&tree, &["switch", "-q", "-c", "feat/one"])?;
    let bin = scratch.root.join("bin");
    fs::create_dir_all(&bin)?;
    let real_git = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v git"])
            .output()?
            .stdout,
    )?;
    std::os::unix::fs::symlink(real_git.trim(), bin.join("git"))?;
    scratch.project("atlas", &note("atlas", "", &ran_in(&tree, "review")))?;

    let out = collect(
        scratch
            .cmd(&["cleanup", "--project", "atlas"])
            .env("PATH", &bin),
    )?;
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
