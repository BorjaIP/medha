use std::fs;
use std::path::Path;
use std::process::Command;

use crate::common::{Scratch, TestResult, read};

use super::{TITLE, repo, world};

#[test]
fn create_hands_the_rendered_body_to_gh_and_removes_the_file() -> TestResult {
    let world = world("pr-create")?;
    let dir = repo(&world, "topic/pr")?;
    let dry = world.dry(&[])?;
    let out = world.pr(&["--base", "trunk", "--draft"], Some(&dir))?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "https://github.com/acme/demo/pull/7\n");
    assert_eq!(read(&world.scratch.root.join("gh-body"))?, dry.stdout);
    let args = read(&world.scratch.root.join("gh-args"))?;
    let args: Vec<&str> = args.lines().collect();
    assert_eq!(&args[..2], ["pr", "create"]);
    for pair in [
        ["--title", TITLE],
        ["--base", "trunk"],
        ["--head", "topic/pr"],
    ] {
        assert!(args.windows(2).any(|w| w == pair), "{pair:?} in {args:?}");
    }
    assert!(args.contains(&"--draft"));
    let path = read(&world.scratch.root.join("gh-body-path"))?;
    assert!(path.starts_with(&world.tmp.display().to_string()));
    assert!(!Path::new(&path).exists());
    assert_eq!(fs::read_dir(&world.tmp)?.count(), 0);
    Ok(())
}

#[test]
fn a_finished_pull_request_arms_auto_merge_and_a_draft_does_not() -> TestResult {
    let world = world("pr-auto")?;
    let dir = repo(&world, "topic/pr")?;
    let merges = world.scratch.root.join("gh-merge");

    let out = world.pr(&[], Some(&dir))?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "https://github.com/acme/demo/pull/7 · auto-merge armed\n"
    );
    assert_eq!(
        read(&merges)?,
        "pr merge 7 --auto --squash --delete-branch\n"
    );

    fs::remove_file(&merges)?;
    for flag in ["--draft", "--no-auto"] {
        let out = world.pr(&[flag], Some(&dir))?;
        assert_eq!(
            out.stdout, "https://github.com/acme/demo/pull/7\n",
            "{flag}"
        );
    }
    assert!(!merges.exists());

    fs::write(world.scratch.root.join("gh-merge-fail"), "")?;
    let out = world.pr(&[], Some(&dir))?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "https://github.com/acme/demo/pull/7 · auto-merge not armed: X auto-merge is not allowed\n"
    );
    Ok(())
}

#[test]
fn a_detached_head_is_refused_before_gh_runs() -> TestResult {
    let world = world("pr-detached")?;
    let dir = repo(&world, "topic/pr")?;
    let status = Command::new("git")
        .arg("-C")
        .arg(&dir)
        .args(["checkout", "-q", "--detach"])
        .status()?;
    assert!(status.success());
    let out = world.pr(&[], Some(&dir))?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("not on a branch"), "{}", out.stderr);
    assert!(!world.called());
    Ok(())
}

#[test]
fn a_failing_gh_is_exit_1_with_its_message_and_leaves_no_file() -> TestResult {
    let world = world("pr-gh-fails")?;
    let dir = repo(&world, "topic/pr")?;
    fs::write(world.scratch.root.join("gh-fail"), "")?;
    let out = world.pr(&[], Some(&dir))?;
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert!(out.stderr.contains("not authenticated"), "{}", out.stderr);
    assert_eq!(fs::read_dir(&world.tmp)?.count(), 0);
    Ok(())
}

#[test]
fn a_missing_required_flag_is_a_usage_error() -> TestResult {
    let scratch = Scratch::new("pr-usage")?;
    let out = scratch.run(&["pr", "--title", TITLE])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    Ok(())
}
