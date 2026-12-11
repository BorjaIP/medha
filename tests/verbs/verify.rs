use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::common::{Out, Scratch, TestResult, collect, note, read, task};

const RUNNING: &str = "owner::agent status::in-progress priority::high type::feature slug::wire-it";

fn board(
    scratch: &Scratch,
    command: &str,
    tasks: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let file = scratch.project("atlas", &note("atlas", "", tasks))?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        format!("written-by: me\ncommand: {command}\n"),
    )?;
    Ok(file)
}

fn verify(scratch: &Scratch, extra: &[&str]) -> Result<Out, Box<dyn std::error::Error>> {
    let mut args = vec!["verify", "wire-it", "--project", "atlas"];
    args.extend(extra);
    scratch.run(&args)
}

fn running(blocks: &[&str]) -> String {
    task(RUNNING, blocks)
}

#[test]
fn a_pass_is_stamped_logged_and_summarised() -> TestResult {
    let scratch = Scratch::new("verify-pass")?;
    let file = board(&scratch, "echo hi", &running(&["**Title:** Wire it"]))?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.starts_with("wire-it: passed in 0s (rc=0, log .verify/wire-it.log, sha 98ea6e4f216f)\nwire-it: judged sha:none\n"),
        "{}",
        out.stdout
    );
    assert!(out.stderr.contains("stamping sha:none"), "{}", out.stderr);
    assert!(
        out.stderr
            .contains("--- last lines of the acceptance command ---\nhi\n"),
        "{}",
        out.stderr
    );
    let text = read(&file)?;
    assert!(
        text.contains(
            "  **Run:** verified 2026-12-09 10:00 · outcome passed · sha:none · confidence 65\n"
        ),
        "{text}"
    );
    assert_eq!(
        read(
            &scratch
                .project_dir("atlas")
                .join(".verify")
                .join("wire-it.log")
        )?,
        "hi\n"
    );
    let tmp: Vec<_> = fs::read_dir(scratch.project_dir("atlas").join(".verify"))?.collect();
    assert_eq!(tmp.len(), 1, "a scratch file was left behind: {tmp:?}");
    Ok(())
}

#[test]
fn a_failure_exits_5_and_still_prints_the_receipt() -> TestResult {
    let scratch = Scratch::new("verify-fail")?;
    let file = board(
        &scratch,
        "echo boom; echo bang >&2; exit 3",
        &running(&[
            "**Title:** Wire it",
            "**Run:** started 2026-12-01 09:00 · outcome passed · sha:abc1234",
        ]),
    )?;
    let out = verify(&scratch, &["--json"])?;
    assert_eq!(out.code, 5, "{}", out.stderr);
    let json: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(
        (json["outcome"].clone(), json["exit_code"].clone()),
        ("failed".into(), 3.into())
    );
    assert_eq!(json["log_path"], ".verify/wire-it.log");
    assert_eq!(
        json["boundary_violations"].as_array().map(Vec::len),
        Some(0)
    );
    assert!(out.stderr.contains("boom\nbang\n"), "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains(
            "**Run:** started 2026-12-01 09:00 · outcome failed · sha:none · confidence 0\n"
        ),
        "{text}"
    );
    assert_eq!(text.matches("outcome").count(), 1);
    Ok(())
}

#[test]
fn dry_run_says_what_would_run_and_creates_nothing() -> TestResult {
    let scratch = Scratch::new("verify-dry")?;
    let file = board(&scratch, "make check", &running(&["**Title:** Wire it"]))?;
    let before = fs::read(&file)?;
    let out = verify(&scratch, &["--dry-run"])?;
    assert_eq!(out.code, 0);
    assert!(
        out.stdout.starts_with("would run in ") && out.stdout.ends_with(":\n  make check\n"),
        "{}",
        out.stdout
    );
    let json: Value = serde_json::from_str(&verify(&scratch, &["--dry-run", "--json"])?.stdout)?;
    assert_eq!(
        (json["dry_run"].clone(), json["command"].clone()),
        (true.into(), "make check".into())
    );
    assert_eq!(fs::read(&file)?, before);
    assert!(!scratch.project_dir("atlas").join(".verify").exists());
    Ok(())
}

#[test]
fn a_command_that_outlives_the_cap_is_killed_and_fails() -> TestResult {
    let scratch = Scratch::new("verify-timeout")?;
    let file = board(&scratch, "sleep 30", &running(&["**Title:** Wire it"]))?;
    let started = std::time::Instant::now();
    let mut cmd = scratch.cmd(&["verify", "wire-it", "--project", "atlas"]);
    let out = crate::common::collect(cmd.env("MEDHA_VERIFY_TIMEOUT", "1"))?;
    assert!(
        started.elapsed().as_secs() < 20,
        "the command was not killed"
    );
    assert_eq!(out.code, 5, "{}", out.stderr);
    assert!(read(&file)?.contains("outcome failed"));
    Ok(())
}

#[test]
fn refusals_have_their_own_exit_codes() -> TestResult {
    let scratch = Scratch::new("verify-refusals")?;
    let tasks = [
        task(
            "owner::agent status::backlog priority::low type::chore slug::later",
            &["**Title:** Later"],
        ),
        task(
            "owner::agent status::done priority::low type::chore slug::old",
            &["**Title:** Old"],
        ),
        task(
            "owner::agent priority::low type::chore slug::nostatus",
            &["**Title:** No status"],
        ),
        task(
            "owner::agent status::review priority::low type::chore slug::quoted",
            &[
                "**Title:** Quoted",
                "**Trace:** [m1](pkm/private/sessions/hermes/m1.md) says it passed",
            ],
        ),
    ]
    .concat();
    let file = board(&scratch, "true", &tasks)?;
    let before = fs::read(&file)?;
    for (slug, code, needle) in [
        ("later", 6, "later is in backlog; start it first"),
        ("old", 3, "old is already done; refusing to re-verify"),
        ("nostatus", 4, "nostatus has no status:: field"),
        ("quoted", 7, "testimony, not evidence"),
        ("missing", 1, "task missing not found"),
        ("Not_Kebab", 2, "kebab-case"),
    ] {
        let out = scratch.run(&["verify", slug, "--project", "atlas"])?;
        assert_eq!(out.code, code, "{slug}: {}", out.stderr);
        assert!(out.stderr.contains(needle), "{slug}: {}", out.stderr);
    }
    let positional =
        scratch.run(&["verify", &file.display().to_string(), "later", "--", "true"])?;
    assert_eq!(positional.code, 2);
    assert_eq!(fs::read(&file)?, before);
    assert!(!scratch.project_dir("atlas").join(".verify").exists());
    Ok(())
}

#[test]
fn an_agent_command_is_refused_and_a_persons_is_not() -> TestResult {
    let scratch = Scratch::new("verify-author")?;
    let file = board(&scratch, "echo ran", &running(&["**Title:** Wire it"]))?;
    let verify_md = scratch.project_dir("atlas").join("verify.md");

    fs::write(&verify_md, "written-by: agent\ncommand: echo ran\n")?;
    let out = verify(&scratch, &["--json"])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    let json: Value = serde_json::from_str(&out.stderr)?;
    assert_eq!(
        (json["code"].clone(), json["error"].clone()),
        (18.into(), "untrusted".into())
    );
    assert!(out.stderr.contains("written-by: agent"), "{}", out.stderr);
    assert!(
        out.stderr
            .contains("A person writes the acceptance command"),
        "{}",
        out.stderr
    );
    assert!(!scratch.project_dir("atlas").join(".verify").exists());
    let text = read(&file)?;
    assert!(!text.contains("outcome"), "{text}");

    fs::write(
        &verify_md,
        "written-by: agent\ntrusted: true\ncommand: echo ran\n",
    )?;
    assert_eq!(verify(&scratch, &[])?.code, 0);

    fs::write(&verify_md, "command: echo ran\n")?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 18, "{}", out.stderr);
    assert!(out.stderr.contains("no 'written-by:'"), "{}", out.stderr);

    fs::write(&verify_md, "written-by: me\ncommand: echo ran\n")?;
    assert_eq!(verify(&scratch, &[])?.code, 0);
    Ok(())
}

#[test]
fn the_command_must_come_from_a_person() -> TestResult {
    let scratch = Scratch::new("verify-command")?;
    let file = board(&scratch, "true", &running(&["**Title:** Wire it"]))?;
    let verify_md = scratch.project_dir("atlas").join("verify.md");
    fs::write(&verify_md, "# command: bash tests/run.sh\n")?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 2);
    assert!(
        out.stderr.contains("has no 'command:' line"),
        "{}",
        out.stderr
    );
    fs::remove_file(&verify_md)?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 2);
    assert!(
        out.stderr
            .contains("the acceptance command is written by a person"),
        "{}",
        out.stderr
    );
    fs::write(&verify_md, "written-by: me\ncommand: true\n")?;
    fs::write(
        &file,
        note(
            "atlas",
            "repo: /nowhere/at/all\n",
            &running(&["**Title:** x"]),
        ),
    )?;
    let out = verify(&scratch, &[])?;
    assert_eq!(out.code, 2);
    assert!(
        out.stderr
            .contains("run directory does not exist: /nowhere/at/all"),
        "{}",
        out.stderr
    );
    Ok(())
}

#[test]
fn a_crlf_bom_board_keeps_its_bytes() -> TestResult {
    let scratch = Scratch::new("verify-crlf")?;
    let text = format!(
        "\u{feff}{}",
        note("atlas", "", &running(&["**Title:** Wire it"])).replace('\n', "\r\n")
    );
    let file = scratch.project("atlas", &text)?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        "written-by: me\ncommand: true\n",
    )?;
    assert_eq!(verify(&scratch, &[])?.code, 0);
    let after = fs::read_to_string(&file)?;
    assert!(after.starts_with("\u{feff}---\r\n"), "{after:?}");
    assert!(after.contains("  **Title:** Wire it\r\n  **Run:** verified 2026-12-09 10:00 · outcome passed · sha:none · confidence 65\r\n"), "{after:?}");
    assert!(
        !after.replace("\r\n", "").contains('\n'),
        "a bare LF crept in: {after:?}"
    );
    Ok(())
}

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

/// A repository holding an untracked `passed.txt`, the only tree the acceptance command passes in.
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
    board(
        scratch,
        "test -f passed.txt",
        &running(&[&format!(
            "**Run:** started 2026-12-10 09:00 \u{b7} checkout:{}",
            checkout.display()
        )]),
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
