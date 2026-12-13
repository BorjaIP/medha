use std::fs;
use std::path::PathBuf;

use crate::common::{Scratch, TestResult, note, read, task};
use crate::queue::{commit, fake_gh_answers, git, repo_on_a_branch, run_with_path};

const OLD: &str = "owner::agent priority::low type::chore";

struct Vault {
    atlas: PathBuf,
    gh: PathBuf,
    on_main: String,
    merged: String,
}

fn vault(scratch: &Scratch) -> Result<Vault, Box<dyn std::error::Error>> {
    let (repo, base, _head) = repo_on_a_branch(scratch)?;
    git(&repo, &["checkout", "-q", "trunk"])?;
    let on_main = commit(&repo, "three\n")?;
    let foreign = format!(
        "**Run:** started 2026-12-09 09:00 · branch feat · base {base} · outcome passed · sha:{on_main} · ended 2026-12-09 10:00"
    );
    let tasks = [
        task(
            &format!("status::backlog {OLD} slug::released"),
            &["**Run:** started 2026-12-08 09:00 · agent claude-code"],
        ),
        task(
            &format!("status::blocked {OLD} slug::shipped"),
            &[
                "**Run:** started 2026-12-08 09:00 · ended 2026-12-08 11:00 · blocked",
                "**Note:** shipped as PR #7, a person closes it",
            ],
        ),
        task(
            &format!("status::done {OLD} slug::legacy"),
            &[
                "**Run:** started 2026-12-01 09:00 · outcome passed",
                "**Trace:** abc1234",
            ],
        ),
        task(
            &format!("status::done {OLD} slug::foreign"),
            &[&foreign, "**Trace:** PR #8 landed"],
        ),
        task(
            &format!("status::done {OLD} slug::tooling"),
            &[
                "**Baseline:** skipped · repo not found · 2026-12-09 09:00",
                "**Run:** started 2026-12-09 09:00 · ended 2026-12-09 10:00 · outcome passed",
                "**Trace:** abc1234",
            ],
        ),
    ]
    .concat();
    let atlas = scratch.project(
        "atlas",
        &note("atlas", &format!("repo: {}\n", repo.display()), &tasks),
    )?;
    let merged = |oid: &str| format!(r#"{{"state":"MERGED","mergeCommit":{{"oid":"{oid}"}}}}"#);
    let gh = fake_gh_answers(
        &scratch.root.join("gh"),
        &[(7, &merged(&base)), (8, &merged(&on_main))],
    )?;
    Ok(Vault {
        atlas,
        gh,
        on_main,
        merged: base,
    })
}

#[test]
fn receipts_names_each_finding_and_the_command_that_resolves_it() -> TestResult {
    let scratch = Scratch::new("lint-receipts")?;
    let found = vault(&scratch)?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        "command: true\nwritten-by: me\n",
    )?;
    scratch.project("olfon", &note("olfon", "", ""))?;
    let before = read(&found.atlas)?;
    let out = run_with_path(&scratch, &found.gh, &["lint", "--receipts"])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    let lines: Vec<&str> = out.stdout.lines().collect();
    let has = |part: &str| lines.iter().any(|line| line.contains(part));
    let release = "atlas/released: backlog with an open Run; run: medha done released --project atlas --release \"close the run an earlier release left open\"";
    assert!(has(release), "{}", out.stdout);
    let shipped = "atlas/shipped: blocked and PR #7 is merged; run: medha done shipped --project atlas --merged 7 --lesson \"<…>\"";
    assert!(has(shipped), "{}", out.stdout);
    assert!(has("atlas/legacy: legacy: no ended"), "{}", out.stdout);
    let sha = &found.on_main;
    let foreign = format!(
        "atlas/foreign: the receipt sha {sha} is not on feat; run: medha lint --receipts --annotate"
    );
    assert!(has(&foreign), "{}", out.stdout);
    assert!(
        has("atlas/tooling: baseline skipped (repo not found)"),
        "{}",
        out.stdout
    );
    assert!(
        has(
            "atlas: verify.md approves its command by a declaration; run: medha acceptance atlas --approve"
        ),
        "{}",
        out.stdout
    );
    assert!(
        has(
            "olfon: no verify.md; run: medha acceptance olfon --propose, then medha acceptance olfon --approve"
        ),
        "{}",
        out.stdout
    );
    assert_eq!(read(&found.atlas)?, before, "the report writes nothing");
    assert!(!scratch.project_dir("atlas").join("logs").exists());
    Ok(())
}

#[test]
fn receipts_of_one_project_and_a_clean_vault_say_nothing_more() -> TestResult {
    let scratch = Scratch::new("lint-receipts-project")?;
    let found = vault(&scratch)?;
    scratch.project("olfon", &note("olfon", "", ""))?;
    let only = run_with_path(
        &scratch,
        &found.gh,
        &["lint", "--receipts", "--project", "olfon"],
    )?;
    assert_eq!(only.code, 1, "{}", only.stdout);
    assert!(!only.stdout.contains("atlas"), "{}", only.stdout);
    let clean = Scratch::new("lint-receipts-clean")?;
    clean.project("quiet", &note("quiet", "", ""))?;
    fs::write(
        clean.project_dir("quiet").join("verify.md"),
        "command: true\n",
    )?;
    let out = clean.run(&["lint", "--receipts"])?;
    assert_eq!((out.code, out.stdout.as_str()), (0, ""), "{}", out.stderr);
    for flags in [["--annotate"], ["--project"]] {
        let out = clean.run(&[&["lint"], &flags[..]].concat())?;
        assert_eq!(out.code, 2, "{flags:?}: {}", out.stderr);
    }
    Ok(())
}

#[test]
fn annotate_appends_one_note_and_one_event_and_nothing_else() -> TestResult {
    let scratch = Scratch::new("lint-annotate")?;
    let found = vault(&scratch)?;
    let before = read(&found.atlas)?;
    let args = ["lint", "--receipts", "--annotate"];
    let out = run_with_path(&scratch, &found.gh, &args)?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stdout.contains("annotated atlas/foreign"),
        "{}",
        out.stdout
    );
    let after = read(&found.atlas)?;
    let note = format!(
        "  **Note:** audit 2026-12-09: receipt sha {} is not this task's; landed as PR #8 {}\n",
        found.on_main, found.on_main
    );
    assert_eq!(
        after,
        before.replacen(
            "  **Trace:** PR #8 landed\n",
            &format!("  **Trace:** PR #8 landed\n{note}"),
            1
        )
    );
    let log = read(&scratch.project_dir("atlas").join("logs/2026-12.md"))?;
    assert_eq!(log.matches("audited · foreign").count(), 1, "{log}");

    let again = run_with_path(&scratch, &found.gh, &args)?;
    assert!(!again.stdout.contains("foreign"), "{}", again.stdout);
    assert_eq!(read(&found.atlas)?, after);
    let log = read(&scratch.project_dir("atlas").join("logs/2026-12.md"))?;
    assert_eq!(log.matches("audited · foreign").count(), 1, "{log}");
    assert!(!found.merged.is_empty());
    Ok(())
}
