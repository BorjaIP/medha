use std::path::PathBuf;

use serde_json::Value;

use crate::common::{Scratch, TestResult, note, read, task};

fn done(slug: &str, extra: &[&str]) -> String {
    let mut blocks = vec![format!("**Title:** Task {slug}")];
    blocks.extend(extra.iter().map(|s| (*s).to_owned()));
    let refs: Vec<&str> = blocks.iter().map(String::as_str).collect();
    task(
        &format!("owner::me status::done priority::low type::chore slug::{slug}"),
        &refs,
    )
    .replacen("- [ ]", "- [x]", 1)
}

fn open(slug: &str) -> String {
    task(
        &format!("owner::me status::backlog priority::low type::chore slug::{slug}"),
        &["**Title:** Still open"],
    )
}

fn board(scratch: &Scratch, tasks: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    scratch.project("atlas", &note("atlas", "", tasks))
}

fn log_of(scratch: &Scratch) -> Result<String, Box<dyn std::error::Error>> {
    read(&scratch.project_dir("atlas").join("logs/2026-12.md"))
}

#[test]
fn moves_every_done_task_under_one_lock_and_lints_clean() -> TestResult {
    let scratch = Scratch::new("archive-all")?;
    let tasks = format!(
        "{}{}{}",
        done("one", &["**Run:** ran"]),
        open("two"),
        done("three", &["**Trace:** [[notes/x]]"])
    );
    let file = board(&scratch, &tasks)?;
    let dir = scratch.project_dir("atlas");
    std::fs::create_dir_all(dir.join("notes"))?;
    let out = scratch.run(&["archive", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        format!(
            "Archived 2 task(s) from atlas:\n  - one: Task one\n  - three: Task three\nLogs: {}/logs\n",
            dir.display()
        )
    );
    let text = read(&file)?;
    assert!(
        text.contains("slug::two") && !text.contains("slug::one") && !text.contains("slug::three")
    );
    let log = log_of(&scratch)?;
    assert!(log.contains("· archived · one\n- [x] #task"), "{log}");
    assert!(
        log.contains("**Run:** ran") && log.contains("· archived · three"),
        "{log}"
    );
    let lint = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(
        (lint.code, lint.stdout.as_str()),
        (0, ""),
        "{}",
        lint.stderr
    );

    let again = scratch.run(&["archive", "atlas"])?;
    assert_eq!(
        (again.code, again.stdout.as_str()),
        (0, "No done tasks to archive in atlas.\n")
    );
    Ok(())
}

#[test]
fn dry_run_writes_nothing() -> TestResult {
    let scratch = Scratch::new("archive-dry")?;
    let file = board(&scratch, &done("one", &[]))?;
    let before = read(&file)?;
    let out = scratch.run(&["archive", "atlas", "--dry-run", "--json"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json: Value = serde_json::from_str(&out.stdout)?;
    assert_eq!(json["dry_run"], true);
    assert_eq!(json["archived"][0]["slug"], "one");
    assert_eq!(read(&file)?, before);
    assert!(!scratch.project_dir("atlas").join("logs").exists());
    Ok(())
}

#[test]
fn explicit_slugs_are_validated_before_anything_is_written() -> TestResult {
    let scratch = Scratch::new("archive-explicit")?;
    let tasks = format!("{}{}", done("one", &[]), open("two"));
    let file = board(&scratch, &tasks)?;
    let before = read(&file)?;
    for (slug, code) in [("ghost", 3), ("two", 3)] {
        let out = scratch.run(&["archive", "atlas", "one", slug])?;
        assert_eq!(out.code, code, "{slug}: {}", out.stderr);
        assert_eq!(read(&file)?, before);
        assert!(!scratch.project_dir("atlas").join("logs").exists());
    }
    let bad = scratch.run(&["archive", "atlas", "Not Kebab"])?;
    assert_eq!(bad.code, 2, "{}", bad.stderr);

    let ok = scratch.run(&["archive", "atlas", "one", "one"])?;
    assert_eq!(ok.code, 0, "{}", ok.stderr);
    assert_eq!(log_of(&scratch)?.matches("· archived · one").count(), 1);
    Ok(())
}

#[test]
fn a_slug_already_in_the_month_log_is_skipped_or_refused() -> TestResult {
    let scratch = Scratch::new("archive-twice")?;
    let tasks = done("one", &[]);
    let file = board(&scratch, &tasks)?;
    assert_eq!(scratch.run(&["archive", "atlas"])?.code, 0);
    std::fs::write(&file, note("atlas", "", &tasks))?;

    let explicit = scratch.run(&["archive", "atlas", "one"])?;
    assert_eq!(explicit.code, 4, "{}", explicit.stderr);
    let all = scratch.run(&["archive", "atlas"])?;
    assert_eq!(all.code, 0, "{}", all.stderr);
    assert!(
        all.stdout
            .contains("Skipped 1:\n  - one (already archived in 2026-12)\n"),
        "{}",
        all.stdout
    );
    assert!(read(&file)?.contains("slug::one"));
    Ok(())
}

#[test]
fn crlf_bom_and_secrets_survive_the_move() -> TestResult {
    let scratch = Scratch::new("archive-bytes")?;
    let token = "Zk3JqP9xLm2Vb7TnWc4RdY8sHf5GuA1e";
    let text = note(
        "atlas",
        "",
        &done("one", &[&format!("**Note:** id {token}")]),
    )
    .replace('\n', "\r\n");
    let file = scratch.project("atlas", &format!("\u{feff}{text}"))?;
    let out = scratch.run(&["archive", "atlas", "one"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stderr.contains("redacted"), "{}", out.stderr);
    let project = std::fs::read(&file)?;
    assert!(project.starts_with("\u{feff}---\r\n".as_bytes()));
    assert!(
        !String::from_utf8(project)?
            .replace("\r\n", "")
            .contains("slug::one")
    );
    let log = log_of(&scratch)?;
    assert!(log.contains("[redacted]") && !log.contains(token), "{log}");
    assert!(
        log.contains("\r\n- [x] #task") || log.contains("\n- [x] #task"),
        "{log}"
    );
    Ok(())
}

#[test]
fn a_path_to_project_md_works_without_a_vault_lookup() -> TestResult {
    let scratch = Scratch::new("archive-path")?;
    let file = board(&scratch, &done("one", &[]))?;
    let out = scratch.run(&["archive", &file.display().to_string()])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(log_of(&scratch)?.contains("· archived · one"));
    Ok(())
}
