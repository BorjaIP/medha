use std::path::PathBuf;

use serde_json::Value;

use crate::common::{Scratch, TestResult, note, read, task};

mod known;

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

fn archived_of(scratch: &Scratch) -> Result<String, Box<dyn std::error::Error>> {
    read(&scratch.project_dir("atlas").join("archived.md"))
}

#[test]
fn block_lands_verbatim_and_the_board_keeps_a_stub() -> TestResult {
    let scratch = Scratch::new("archive-stub")?;
    let block = done(
        "one",
        &["**Run:** finished 2026-12-08 · harness:claude-code"],
    );
    let file = board(&scratch, &format!("{block}{}", open("two")))?;
    let out = scratch.run(&["archive", "atlas", "one"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);

    let archived = archived_of(&scratch)?;
    assert!(
        archived.starts_with(
            "---\ntitle: Tasks archived\ntags: [medha, archive]\n---\n\n# Tasks archived\n"
        ),
        "{archived}"
    );
    assert!(
        archived.contains(&format!("## one\n\n{}", block.trim_end())),
        "{archived}"
    );

    let board_text = read(&file)?;
    let stub = "- [x] #task owner::me status::done priority::low type::chore slug::one\n  \
                **Title:** Task one\n  **Run:** finished 2026-12-08 · harness:claude-code\n  \
                **Trace:** the whole block, verbatim, is in [[archived#one]]\n";
    assert!(board_text.contains(stub), "{board_text}");
    assert!(board_text.contains("slug::two"), "{board_text}");

    let log = log_of(&scratch)?;
    assert!(log.contains("- 2026-12-09 10:00 · archived · one"), "{log}");
    assert!(
        !log.lines().any(|line| line.starts_with("- [x] #task")),
        "{log}"
    );

    let lint = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(lint.code, 0, "{}", lint.stderr);
    assert!(lint.stdout.contains("0 error(s)"), "{}", lint.stdout);
    Ok(())
}

#[test]
fn moves_every_done_task_under_one_lock_and_lints_clean() -> TestResult {
    let scratch = Scratch::new("archive-all")?;
    let tasks = format!(
        "{}{}{}",
        done(
            "one",
            &["**Run:** finished 2026-12-08 · harness:claude-code"]
        ),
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
            "Archived 2 task(s) from atlas:\n  - one: Task one\n  - three: Task three\nArchived: {}/archived.md\n",
            dir.display()
        )
    );
    let text = read(&file)?;
    assert!(text.contains("slug::two"), "{text}");
    assert!(text.contains("[[archived#one]]") && text.contains("[[archived#three]]"));
    assert!(text.contains("**Run:** finished 2026-12-08 · harness:claude-code\n"));

    let archived = archived_of(&scratch)?;
    assert!(archived.contains("## one\n\n- [x] #task") && archived.contains("## three\n\n"));
    let log = log_of(&scratch)?;
    assert_eq!(log.matches("· archived ·").count(), 2, "{log}");
    assert!(!log.contains("\n- [x] #task"), "{log}");

    let lint = scratch.run(&["lint", &file.display().to_string()])?;
    assert_eq!(lint.code, 0, "{}", lint.stderr);
    assert!(lint.stdout.contains("0 error(s)"), "{}", lint.stdout);

    let again = scratch.run(&["archive", "atlas"])?;
    assert_eq!(
        (again.code, again.stdout.as_str()),
        (
            0,
            "No done tasks to archive in atlas.\nSkipped 2:\n  - one (already in archived.md)\n  - three (already in archived.md)\n"
        )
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
    let dir = scratch.project_dir("atlas");
    assert!(!dir.join("logs").exists());
    assert!(!dir.join("archived.md").exists());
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
        assert!(!scratch.project_dir("atlas").join("archived.md").exists());
    }
    let bad = scratch.run(&["archive", "atlas", "Not Kebab"])?;
    assert_eq!(bad.code, 2, "{}", bad.stderr);

    let ok = scratch.run(&["archive", "atlas", "one", "one"])?;
    assert_eq!(ok.code, 0, "{}", ok.stderr);
    assert_eq!(archived_of(&scratch)?.matches("## one\n").count(), 1);
    assert_eq!(log_of(&scratch)?.matches("· archived · one").count(), 1);
    Ok(())
}

#[test]
fn a_slug_already_in_archived_md_is_skipped_or_refused() -> TestResult {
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
            .contains("Skipped 1:\n  - one (already in archived.md)\n"),
        "{}",
        all.stdout
    );
    assert!(read(&file)?.contains("slug::one"));
    assert_eq!(archived_of(&scratch)?.matches("## one\n").count(), 1);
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
    let board_text = String::from_utf8(project)?;
    assert!(board_text.contains("[[archived#one]]"), "{board_text}");
    let archived = archived_of(&scratch)?;
    assert!(
        archived.contains("[redacted]") && !archived.contains(token),
        "{archived}"
    );
    assert!(
        archived.contains("\r\n- [x] #task") || archived.contains("\n- [x] #task"),
        "{archived}"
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
    assert!(archived_of(&scratch)?.contains("## one"));
    Ok(())
}

#[test]
fn a_run_note_that_names_harness_in_prose_still_carries_the_spec() -> TestResult {
    let scratch = Scratch::new("archive-harness-prose")?;
    let block = done(
        "one",
        &["**Run:** finished 2026-12-08 · harness restart mid-task · harness hermes:deepseek"],
    );
    let file = board(&scratch, &block)?;
    let out = scratch.run(&["archive", "atlas", "one"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let board_text = read(&file)?;
    assert!(
        board_text.contains("**Run:** finished 2026-12-08 · harness hermes:deepseek\n"),
        "{board_text}"
    );
    Ok(())
}
