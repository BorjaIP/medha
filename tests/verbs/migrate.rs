use std::fs;
use std::path::PathBuf;

use crate::common::{Scratch, TestResult, read};

const OLD: &str = "---\ntitle: Legacy\ncreated: Friday\nproject: legacy\nstatus: active\n---\n# Legacy\n\n> A legacy project.\n\n## Plans\n\n| a |\n\n## Tasks\n\n- [ ] #task owner::me status::review type::review priority::high\n  **Title:** Verify: Check the thing\n  **Artifact:** [[p]]\n\n- [ ] #task owner::agent status::approved type::fix\n  **Title:** Check the thing\n";

fn old_project(scratch: &Scratch, text: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let dir = scratch.root.join("old");
    fs::create_dir_all(dir.join("plans"))?;
    fs::create_dir_all(dir.join("tasks"))?;
    fs::write(dir.join("project.md"), text)?;
    fs::write(dir.join("plans").join("p.md"), "plan\n")?;
    fs::write(dir.join("tasks").join("history.md"), "history\n")?;
    fs::write(dir.join("GOAL.md"), "goal\n")?;
    Ok(dir)
}

#[test]
fn dry_run_migrates_a_copy_and_leaves_the_source() -> TestResult {
    let scratch = Scratch::new("migrate-dry")?;
    let dir = old_project(&scratch, OLD)?;
    let dest = scratch.root.join("copy");
    let out = scratch.run(&[
        "migrate",
        &dir.display().to_string(),
        "--dest",
        &dest.display().to_string(),
        "--repo",
        "/r/x",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("Tasks converted: 2"), "{}", out.stdout);
    assert!(
        out.stdout
            .contains("check-the-thing-2: approved -> backlog")
    );
    assert_eq!(read(&dir.join("project.md"))?, OLD);
    assert!(dir.join("plans").join("p.md").is_file());
    let text = read(&dest.join("project.md"))?;
    assert_eq!(
        text,
        "---\ntitle: Legacy\nproject: legacy\nstatus: active\nrepo: /r/x\n---\n# Legacy\n\n> A legacy project.\n\n---\n\n## Tasks\n\n\
         - [ ] #task owner::me status::review priority::high type::review slug::check-the-thing\n  **Title:** Verify: Check the thing\n  **Baseline:** skipped · migrated from the old format · 2026-12-09 10:00\n  **Note:** Legacy links: artifact [[p]]\n\n\
         - [ ] #task owner::agent status::backlog priority::medium type::fix slug::check-the-thing-2\n  **Title:** Check the thing\n"
    );
    let legacy = dest.join("archive-legacy");
    assert_eq!(read(&legacy.join("project.legacy.md"))?, OLD);
    assert_eq!(read(&legacy.join("tasks-history.md"))?, "history\n");
    assert!(legacy.join("plans").join("p.md").is_file() && legacy.join("GOAL.md").is_file());
    assert!(!dest.join("GOAL.md").exists() && !dest.join("plans").join("p.md").exists());
    Ok(())
}

#[test]
fn apply_rewrites_in_place_once() -> TestResult {
    let scratch = Scratch::new("migrate-apply")?;
    let dir = old_project(&scratch, OLD)?;
    let arg = dir.display().to_string();
    let out = scratch.run(&["migrate", &arg, "--apply"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.starts_with("Applying in place:"),
        "{}",
        out.stdout
    );
    assert!(read(&dir.join("project.md"))?.contains("slug::check-the-thing-2"));
    assert_eq!(read(&dir.join("archive-legacy/project.legacy.md"))?, OLD);
    assert!(!dir.join("GOAL.md").exists());

    let after = read(&dir.join("project.md"))?;
    let again = scratch.run(&["migrate", &arg, "--apply"])?;
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert!(
        again.stdout.starts_with("nothing to migrate"),
        "{}",
        again.stdout
    );
    assert_eq!(read(&dir.join("project.md"))?, after);
    Ok(())
}

#[test]
fn an_existing_legacy_copy_is_never_overwritten() -> TestResult {
    let scratch = Scratch::new("migrate-keep")?;
    let dir = old_project(&scratch, OLD)?;
    fs::create_dir_all(dir.join("archive-legacy"))?;
    fs::write(dir.join("archive-legacy/project.legacy.md"), "precious\n")?;
    let out = scratch.run(&["migrate", &dir.display().to_string(), "--apply"])?;
    assert_eq!(out.code, 1);
    assert!(
        out.stderr.contains("refusing to overwrite"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&dir.join("project.md"))?, OLD);
    assert_eq!(
        read(&dir.join("archive-legacy/project.legacy.md"))?,
        "precious\n"
    );
    assert!(dir.join("plans").join("p.md").is_file());
    Ok(())
}

#[test]
fn a_migration_that_fails_lint_exits_5_and_keeps_the_original() -> TestResult {
    let scratch = Scratch::new("migrate-lint")?;
    let bad = OLD.replace("priority::high", "priority::urgent");
    let dir = old_project(&scratch, &bad)?;
    let out = scratch.run(&["migrate", &dir.display().to_string(), "--apply"])?;
    assert_eq!(out.code, 5, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("Lint: FAILED"), "{}", out.stderr);
    assert_eq!(read(&dir.join("archive-legacy/project.legacy.md"))?, bad);
    Ok(())
}

#[test]
fn the_mode_and_the_folder_are_checked() -> TestResult {
    let scratch = Scratch::new("migrate-usage")?;
    let dir = old_project(&scratch, OLD)?;
    let arg = dir.display().to_string();
    assert_eq!(scratch.run(&["migrate", &arg])?.code, 2);
    let both = scratch.run(&["migrate", &arg, "--apply", "--dest", "x"])?;
    assert_eq!(both.code, 2);
    let missing = scratch.run(&["migrate", "nowhere", "--apply"])?;
    assert_eq!(missing.code, 1);
    let inside = scratch.run(&["migrate", &arg, "--dest", &format!("{arg}/copy")])?;
    assert_eq!((inside.code, dir.join("copy").exists()), (1, false));
    let full = scratch.root.join("full");
    fs::create_dir_all(&full)?;
    fs::write(full.join("x"), "keep")?;
    let refused = scratch.run(&["migrate", &arg, "--dest", &full.display().to_string()])?;
    assert_eq!(refused.code, 1);
    assert_eq!(read(&full.join("x"))?, "keep");
    Ok(())
}
