//! `findings`: a review comment becomes one Markdown file, and a finding nobody
//! answered keeps the task from closing.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::common::{Out, Scratch, TestResult, collect, note, read, task};

const FIXTURE: &str = include_str!("../fixtures/pr-review-comment.md");
const FIRST: &str = "src/verbs/findings.rs:41 — the marker comes from the wrong file, so a custom marker never matches.";
const FIRST_ID: &str = "4abe6d8e";
const THIRD_ID: &str = "1671e90d";
const FIELDS: &str = "owner::me status::review priority::low type::chore slug::old";

fn board(scratch: &Scratch) -> Result<PathBuf, Box<dyn std::error::Error>> {
    scratch.project(
        "atlas",
        &note(
            "atlas",
            "repo: acme/demo\n",
            &task(FIELDS, &["**Title:** Old", "**Note:** fixes PR #7"]),
        ),
    )
}

fn body_file(scratch: &Scratch) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = scratch.root.join("body.md");
    fs::write(&path, FIXTURE)?;
    Ok(path)
}

fn findings(scratch: &Scratch, body: &Path) -> Result<Out, Box<dyn std::error::Error>> {
    scratch.run(&[
        "findings",
        "old",
        "--project",
        "atlas",
        "--pr",
        "7",
        "--body-file",
        &body.display().to_string(),
    ])
}

fn file(scratch: &Scratch) -> PathBuf {
    scratch
        .project_dir("atlas")
        .join(".medha")
        .join("findings-7.md")
}

fn answer(scratch: &Scratch, disposition: &str) -> Result<(), Box<dyn std::error::Error>> {
    let text = read(&file(scratch))?;
    let mut out = String::new();
    for line in text.lines() {
        if line.starts_with("- [ ] ") {
            out.push_str(&format!("\n- [x] {disposition}\n"));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    fs::write(file(scratch), out)?;
    Ok(())
}

#[test]
fn a_review_body_becomes_one_markdown_file_with_stable_ids() -> TestResult {
    let scratch = Scratch::new("findings-body")?;
    board(&scratch)?;
    let body = body_file(&scratch)?;
    let out = findings(&scratch, &body)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.contains("3 findings · 3 undecided"),
        "{}",
        out.stdout
    );
    let text = read(&file(&scratch))?;
    assert!(text.starts_with("# Findings · PR 7 · 3 open\n"), "{text}");
    assert!(
        text.contains(&format!("<!-- id {FIRST_ID} -->\n- [ ] {FIRST}\n")),
        "{text}"
    );
    Ok(())
}

#[test]
fn a_finding_nobody_answered_blocks_the_close() -> TestResult {
    let scratch = Scratch::new("findings-open")?;
    let board = board(&scratch)?;
    let body = body_file(&scratch)?;
    assert_eq!(findings(&scratch, &body)?.code, 0);
    let done = scratch.run(&["done", "old", "--project", "atlas"])?;
    assert_eq!(done.code, 20, "{}", done.stderr);
    assert!(done.stderr.contains(FIRST_ID), "{}", done.stderr);
    assert!(done.stderr.contains(FIRST), "{}", done.stderr);
    assert!(read(&board)?.contains("status::review"));
    Ok(())
}

#[test]
fn a_finding_fixed_by_a_sha_closes() -> TestResult {
    let scratch = Scratch::new("findings-fixed")?;
    let board = board(&scratch)?;
    let body = body_file(&scratch)?;
    assert_eq!(findings(&scratch, &body)?.code, 0);
    answer(&scratch, "fixed by abc1234")?;
    let done = scratch.run(&["done", "old", "--project", "atlas"])?;
    assert_eq!(done.code, 0, "{}", done.stderr);
    assert!(read(&board)?.contains("status::done"));
    Ok(())
}

#[test]
fn a_finding_refused_with_a_reason_closes() -> TestResult {
    let scratch = Scratch::new("findings-refused")?;
    board(&scratch)?;
    let body = body_file(&scratch)?;
    assert_eq!(findings(&scratch, &body)?.code, 0);
    answer(
        &scratch,
        "refused: the marker is documented in docs/configuration.md",
    )?;
    let done = scratch.run(&["done", "old", "--project", "atlas"])?;
    assert_eq!(done.code, 0, "{}", done.stderr);
    Ok(())
}

#[test]
fn a_malformed_disposition_blocks_the_close() -> TestResult {
    let scratch = Scratch::new("findings-malformed")?;
    board(&scratch)?;
    let body = body_file(&scratch)?;
    assert_eq!(findings(&scratch, &body)?.code, 0);
    answer(&scratch, "fixed")?;
    let done = scratch.run(&["done", "old", "--project", "atlas"])?;
    assert_eq!(done.code, 20, "{}", done.stderr);
    assert!(done.stderr.contains(FIRST_ID), "{}", done.stderr);
    assert!(
        done.stderr
            .contains("neither 'fixed by <sha>' nor 'refused: <one line>'"),
        "{}",
        done.stderr
    );
    Ok(())
}

#[test]
fn a_refresh_keeps_the_answers_and_drops_a_finding_that_left() -> TestResult {
    let scratch = Scratch::new("findings-refresh")?;
    board(&scratch)?;
    let body = body_file(&scratch)?;
    assert_eq!(findings(&scratch, &body)?.code, 0);
    let once = read(&file(&scratch))?;
    assert_eq!(findings(&scratch, &body)?.code, 0);
    assert_eq!(read(&file(&scratch))?, once, "a second run is a no-op");

    answer(&scratch, "fixed by abc1234")?;
    let out = findings(&scratch, &body)?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.contains("3 findings · 0 undecided"),
        "{}",
        out.stdout
    );
    let text = read(&file(&scratch))?;
    assert!(text.contains("- [x] fixed by abc1234\n"), "{text}");

    let shrunk = FIXTURE.replace(
        "- **docs/ci.md** — the page never says where the review body lives.\n",
        "",
    );
    fs::write(&body, shrunk)?;
    let out = findings(&scratch, &body)?;
    assert!(
        out.stdout.contains("2 findings · 0 undecided"),
        "{}",
        out.stdout
    );
    assert!(
        !read(&file(&scratch))?.contains(THIRD_ID),
        "a gone finding is dropped"
    );
    Ok(())
}

#[cfg(unix)]
fn fake_gh(dir: &Path, comments: serde_json::Value) -> Result<PathBuf, Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(dir)?;
    fs::write(dir.join("comments.json"), comments.to_string())?;
    let script = dir.join("gh");
    fs::write(
        &script,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" > \"$(dirname \"$0\")/args\"\ncat \"$(dirname \"$0\")/comments.json\"\n",
    )?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    Ok(dir.to_path_buf())
}

#[cfg(unix)]
fn with_path(
    scratch: &Scratch,
    bin: &Path,
    args: &[&str],
) -> Result<Out, Box<dyn std::error::Error>> {
    let path = std::env::var("PATH").unwrap_or_default();
    let mut cmd = scratch.cmd(args);
    cmd.env("PATH", format!("{}:{path}", bin.display()));
    collect(&mut cmd)
}

#[cfg(unix)]
#[test]
fn the_comment_is_the_one_the_configured_marker_names() -> TestResult {
    let scratch = Scratch::new("findings-gh")?;
    board(&scratch)?;
    let config = scratch.root.join("config").join("medha").join("config.md");
    let mut text = read(&config)?;
    text.push_str("review: human:review\n");
    fs::write(&config, text)?;
    let bin = fake_gh(
        &scratch.root.join("bin"),
        json!([
            {"body": "## Unrelated\n\n- **a.rs:1** — one\n"},
            {"body": "<!-- human:review -->\n\n- **a.rs:1** — one\n"},
        ]),
    )?;
    let out = with_path(
        &scratch,
        &bin,
        &["findings", "old", "--project", "atlas", "--pr", "7"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        read(&bin.join("args"))?.contains("repos/acme/demo/issues/7/comments"),
        "gh api asks for the configured repository"
    );
    let text = read(&file(&scratch))?;
    assert!(text.starts_with("# Findings · PR 7 · 1 open\n"), "{text}");
    assert!(text.contains("- [ ] a.rs:1 — one\n"), "{text}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_pull_request_with_no_marked_comment_exits_4() -> TestResult {
    let scratch = Scratch::new("findings-none")?;
    board(&scratch)?;
    let bin = fake_gh(
        &scratch.root.join("bin"),
        json!([{"body": "## Unrelated\n\n- **a.rs:1** — one\n"}]),
    )?;
    let out = with_path(
        &scratch,
        &bin,
        &["findings", "old", "--project", "atlas", "--pr", "7"],
    )?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("carries the marker 'pr-agent:review:full'"),
        "{}",
        out.stderr
    );
    assert!(!file(&scratch).exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_marker_on_a_later_page_is_found() -> TestResult {
    let scratch = Scratch::new("findings-pages")?;
    board(&scratch)?;
    let bin = fake_gh(
        &scratch.root.join("bin"),
        json!([[{"body": "## Unrelated\n"}], [
            {"body": "<!-- pr-agent:review:full -->\n\n- **b.rs:2** — two\n"}
        ]]),
    )?;
    let out = with_path(
        &scratch,
        &bin,
        &["findings", "old", "--project", "atlas", "--pr", "7"],
    )?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let args = read(&bin.join("args"))?;
    assert!(
        args.contains("--paginate") && args.contains("--slurp"),
        "{args}"
    );
    assert!(read(&file(&scratch))?.contains("- [ ] b.rs:2 — two\n"));
    Ok(())
}
