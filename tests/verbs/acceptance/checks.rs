use crate::common::{Scratch, TestResult, note, read, task};

fn slipped(
    scratch: &Scratch,
    status: &str,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let tasks = task(
        &format!("owner::agent status::{status} priority::high type::feature slug::x"),
        &["**Title:** x"],
    );
    scratch.project("atlas", &note("atlas", "", &tasks))
}

#[test]
fn a_check_line_lands_on_a_backlog_task() -> TestResult {
    let scratch = Scratch::new("acceptance-check")?;
    let file = slipped(&scratch, "backlog")?;
    let out = scratch.run(&[
        "acceptance",
        "x",
        "--project",
        "atlas",
        "--check",
        "  kind: command · id: fmt · run: cargo fmt  ",
    ])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "x: 1 check(s)\n  id: fmt · kind: command · run: cargo fmt\n"
    );
    let text = read(&file)?;
    assert!(
        text.contains("  **Check:** id: fmt · kind: command · run: cargo fmt\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn a_check_line_past_the_backlog_is_refused_with_the_command_that_fixes_it() -> TestResult {
    let scratch = Scratch::new("acceptance-check-frozen")?;
    for status in ["in-progress", "review", "blocked", "done"] {
        let file = slipped(&scratch, status)?;
        let before = read(&file)?;
        let out = scratch.run(&[
            "acceptance",
            "x",
            "--project",
            "atlas",
            "--check",
            "id: fmt · kind: command · run: cargo fmt",
        ])?;
        assert_eq!(out.code, 3, "{status}: {}", out.stderr);
        assert!(out.stderr.contains(status), "{status}: {}", out.stderr);
        let last = out.stderr.lines().last().unwrap_or_default();
        assert!(
            last.ends_with("medha start atlas x --resume"),
            "{status}: {:?}",
            out.stderr
        );
        assert_eq!(read(&file)?, before, "{status}: the line was written");
    }
    Ok(())
}

#[test]
fn a_check_line_is_parsed_before_it_is_written() -> TestResult {
    let scratch = Scratch::new("acceptance-check-bad")?;
    let file = slipped(&scratch, "backlog")?;
    for (line, want) in [
        ("id: fmt · kind: http · run: x", "unknown kind `http`"),
        ("id: Fmt · kind: manual", "not kebab-case"),
        ("id: a · kind: manual · evidence: x", "unknown key"),
        ("id: a · kind: manual · title: a · b", "is not `key: value`"),
    ] {
        let out = scratch.run(&["acceptance", "x", "--project", "atlas", "--check", line])?;
        assert_eq!(out.code, 2, "{line}: {}", out.stderr);
        assert!(out.stderr.contains(want), "{line}: {}", out.stderr);
    }
    assert!(!read(&file)?.contains("**Check:**"));
    Ok(())
}

#[test]
fn the_same_id_twice_on_one_task_is_refused() -> TestResult {
    let scratch = Scratch::new("acceptance-check-duplicate")?;
    let tasks = task(
        "owner::agent status::backlog priority::high type::feature slug::x",
        &[
            "**Title:** x",
            "**Check:** id: fmt · kind: command · run: cargo fmt",
        ],
    );
    let file = scratch.project("atlas", &note("atlas", "", &tasks))?;
    let out = scratch.run(&[
        "acceptance",
        "x",
        "--project",
        "atlas",
        "--check",
        "id: fmt · kind: command · run: cargo clippy",
    ])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("duplicate id `fmt`"), "{}", out.stderr);
    let text = read(&file)?;
    assert!(!text.contains("cargo clippy"), "{text}");
    Ok(())
}
