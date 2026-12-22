use std::fs;

use super::{Scratch, TestResult, board, note, repository, worktree};

#[test]
fn ignored_trace_must_have_a_surviving_copy() -> TestResult {
    let scratch = Scratch::new("cleanup-trace")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    fs::write(repo.join(".git/info/exclude"), "docs/tasks/\n")?;
    fs::create_dir_all(tree.join("docs/tasks"))?;
    let doc = "docs/tasks/one.md";
    fs::write(tree.join(doc), "evidence")?;
    let tasks = board(&tree, "done").replace("abc1234", &format!("abc1234 · [{doc}](link)"));
    scratch.project("atlas", &note("atlas", "", &tasks))?;

    let out = scratch.run(&["cleanup", "--project", "atlas"])?;
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains(doc));
    assert!(out.stdout.contains("copy it out or commit it"));
    assert_eq!(fs::read_to_string(tree.join(doc))?, "evidence");

    fs::create_dir_all(repo.join("docs/tasks"))?;
    fs::write(repo.join(doc), "different")?;
    let dry = scratch.run(&["cleanup", "--dry-run"])?;
    assert_eq!(dry.code, 1, "{}", dry.stdout);
    fs::copy(tree.join(doc), repo.join(doc))?;
    let main = format!(
        "- [x] #task owner::agent status::done priority::low type::chore slug::main\n  **Title:** Main\n  **Run:** started 2026-12-11 23:36 · checkout:{}\n",
        repo.display()
    );
    scratch.project("atlas", &note("atlas", "", &format!("{tasks}{main}")))?;
    let out = scratch.run(&["cleanup"])?;
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(!tree.exists());
    Ok(())
}

#[test]
fn match_the_whole_path_not_a_suffix() -> TestResult {
    let scratch = Scratch::new("cleanup-trace-path")?;
    let repo = repository(&scratch)?;
    let tree = scratch.root.join("tree");
    worktree(&repo, &tree)?;
    fs::write(repo.join(".git/info/exclude"), "*.md\n")?;
    fs::write(tree.join("report.md"), "unrelated")?;
    let tasks = board(&tree, "done").replace("abc1234", "docs/report.md");
    scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&["cleanup", "--dry-run"])?;
    assert_eq!(out.code, 0, "{}", out.stdout);

    let file = tree.join("long report.md");
    fs::write(&file, "evidence")?;
    let tasks = board(&tree, "done").replace("abc1234", &format!("{}. More", file.display()));
    scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&["cleanup"])?;
    assert_eq!(out.code, 1, "{}", out.stdout);
    assert!(out.stdout.contains("long report.md"), "{}", out.stdout);
    assert!(file.is_file());
    Ok(())
}
