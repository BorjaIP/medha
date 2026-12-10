use std::fs;

use serde_json::Value;

use crate::common::{Scratch, TestResult, note, task};

fn dry_run(
    scratch: &Scratch,
    verify_md: &str,
    frontmatter: &str,
) -> Result<Value, Box<dyn std::error::Error>> {
    let tasks = task(
        "owner::agent status::in-progress priority::high type::feature slug::x",
        &["**Title:** x"],
    );
    scratch.project("atlas", &note("atlas", frontmatter, &tasks))?;
    fs::write(scratch.project_dir("atlas").join("verify.md"), verify_md)?;
    let out = scratch.run(&["verify", "x", "--project", "atlas", "--dry-run", "--json"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    Ok(serde_json::from_str(&out.stdout)?)
}

#[test]
fn the_command_is_the_first_line_that_is_not_a_comment() -> TestResult {
    let scratch = Scratch::new("acceptance-command")?;
    let json = dry_run(
        &scratch,
        "# command: no\n  # command: no\n  command :  cargo test --locked  \ncommand: later\n",
        "",
    )?;
    assert_eq!(json["command"], "cargo test --locked");
    Ok(())
}

#[test]
fn the_command_runs_in_the_repo_the_project_declares() -> TestResult {
    let scratch = Scratch::new("acceptance-dir")?;
    let project = fs::canonicalize(scratch.project_dir("atlas"))
        .unwrap_or_else(|_| scratch.project_dir("atlas"));
    fs::create_dir_all(project.join("code"))?;
    fs::create_dir_all(scratch.root.join("elsewhere"))?;
    let cases = [
        ("", project.display().to_string()),
        ("repo: code\n", project.join("code").display().to_string()),
        (
            &format!("repo: {}\n", scratch.root.join("elsewhere").display())[..],
            scratch.root.join("elsewhere").display().to_string(),
        ),
    ];
    for (frontmatter, want) in cases {
        let json = dry_run(&scratch, "command: true\n", frontmatter)?;
        assert_eq!(json["run_dir"], want.as_str(), "{frontmatter}");
    }
    Ok(())
}
