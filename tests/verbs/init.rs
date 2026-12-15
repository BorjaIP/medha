use crate::common::{Scratch, TestResult, read};

#[test]
fn init_writes_the_board_that_add_needs() -> TestResult {
    let scratch = Scratch::new("init-board")?;
    let dir = scratch.project_dir("demo");
    let path = dir.display().to_string();
    let out = scratch.run(&["init", &path])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let board = dir.join("project.md");
    assert!(
        out.stdout
            .contains(&format!("project: {}", board.display())),
        "{}",
        out.stdout
    );
    let text = read(&board)?;
    assert_eq!(
        text,
        "---\ntitle: Demo\nproject: demo\nstatus: active\ntags:\n  - project\n---\n# Demo\n\n> TODO: add a one-line description of this project.\n\n---\n\n## Notes\n\n## Tasks\n"
    );
    let add = scratch.run(&["add", "First task", "--project", "demo"])?;
    assert_eq!(
        (add.code, add.stdout.as_str()),
        (0, "first-task\n"),
        "{}",
        add.stderr
    );
    let anti = read(&dir.join("notes").join("anti-vision.md"))?;
    let lint = scratch.run(&["lint", &board.display().to_string()])?;
    assert_eq!(lint.code, 0, "{}", lint.stderr);
    assert!(
        lint.stdout.contains("anti-vision.md has no dated sentence"),
        "{}",
        lint.stdout
    );
    assert_eq!(anti, read(&dir.join("notes").join("anti-vision.md"))?);
    Ok(())
}

#[test]
fn a_second_init_changes_nothing() -> TestResult {
    let scratch = Scratch::new("init-twice")?;
    let dir = scratch.project_dir("demo");
    let path = dir.display().to_string();
    let first = scratch.run(&["init", &path])?;
    assert_eq!(first.code, 0, "{}", first.stderr);
    let board = read(&dir.join("project.md"))?;
    let verify = read(&dir.join("verify.md"))?;
    let loop_md = read(&dir.join("loop.md"))?;
    let anti = read(&dir.join("notes").join("anti-vision.md"))?;
    let second = scratch.run(&["init", &path])?;
    assert_eq!(second.code, 0, "{}", second.stderr);
    assert_eq!(second.stdout, format!("notes: {path}/notes\n"));
    assert_eq!(read(&dir.join("project.md"))?, board);
    assert_eq!(read(&dir.join("verify.md"))?, verify);
    assert_eq!(read(&dir.join("loop.md"))?, loop_md);
    assert_eq!(read(&dir.join("notes").join("anti-vision.md"))?, anti);
    Ok(())
}

#[test]
fn the_project_flag_names_the_slug() -> TestResult {
    let scratch = Scratch::new("init-flag")?;
    let dir = scratch.project_dir("repo");
    let out = scratch.run(&["init", &dir.display().to_string(), "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&dir.join("project.md"))?;
    assert!(
        text.contains("title: Atlas\nproject: atlas\nstatus: active\n"),
        "{text}"
    );
    assert!(read(&dir.join("loop.md"))?.contains("project: atlas\n"));
    let add = scratch.run(&["add", "Second task", "--project", "atlas"])?;
    assert_eq!(add.code, 0, "{}", add.stderr);
    assert_eq!(add.stdout, "second-task\n");
    Ok(())
}

#[test]
fn a_slug_that_is_not_kebab_case_is_refused() -> TestResult {
    let scratch = Scratch::new("init-usage")?;
    let dir = scratch.project_dir("demo");
    let out = scratch.run(&[
        "init",
        &dir.display().to_string(),
        "--project",
        "Not A Slug",
    ])?;
    assert_eq!(out.code, 2, "{}", out.stdout);
    assert!(
        out.stderr.contains("project must be kebab-case"),
        "{}",
        out.stderr
    );
    assert!(!dir.exists());
    Ok(())
}

#[test]
fn a_directory_that_already_holds_a_medha_tree_is_left_alone() -> TestResult {
    let scratch = Scratch::new("init-vault")?;
    let vault = scratch.vault.display().to_string();
    let out = scratch.run(&["init", &vault])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        (out.stdout.as_str(), out.stderr.as_str()),
        (
            format!("{vault}: already holds a medha/ tree; nothing written\n").as_str(),
            ""
        )
    );
    assert!(!scratch.vault.join("project.md").exists());
    assert!(!scratch.vault.join("notes").exists());
    Ok(())
}
