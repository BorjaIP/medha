use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::common::{Out, Scratch, TestResult, note, read, task};

fn fields(budget: &str) -> String {
    format!("owner::agent status::in-progress priority::high type::feature slug::x {budget}")
}

const RUN: &str = "**Run:** started 2026-12-08 00:00 · ended";

fn board(
    scratch: &Scratch,
    budget: &str,
    blocks: &[&str],
) -> Result<String, Box<dyn std::error::Error>> {
    let neighbour = task(
        "owner::agent status::in-progress priority::high type::feature slug::x-neighbour",
        &["**Title:** neighbour", RUN],
    );
    let mut own = vec!["**Title:** x"];
    own.extend_from_slice(blocks);
    let text = note(
        "atlas",
        "",
        &format!("{neighbour}{}", task(&fields(budget), &own)),
    );
    let file = scratch.project("atlas", &text)?;
    Ok(file.display().to_string())
}

fn exec(scratch: &Scratch, command: &[&str]) -> Result<Out, Box<dyn std::error::Error>> {
    let mut args = vec!["exec", "x", "--project", "atlas", "--"];
    args.extend_from_slice(command);
    scratch.run(&args)
}

fn budget_line(file: &str) -> Result<String, Box<dyn std::error::Error>> {
    Ok(read(Path::new(file))?
        .lines()
        .filter(|line| line.contains("**Budget:**"))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn status_of(file: &str, slug: &str) -> Result<String, Box<dyn std::error::Error>> {
    let text = read(Path::new(file))?;
    let line = text
        .lines()
        .find(|line| {
            line.contains(&format!("slug::{slug} ")) || line.ends_with(&format!("slug::{slug}"))
        })
        .ok_or("no such task")?;
    Ok(line
        .split_whitespace()
        .find(|word| word.starts_with("status::"))
        .unwrap_or_default()
        .to_owned())
}

fn alive(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|pid| {
        Command::new("kill")
            .args(["-0", pid.trim()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })
}

#[test]
fn a_command_inside_every_cap_is_metered_and_left_alone() -> TestResult {
    let scratch = Scratch::new("exec-inside")?;
    let file = board(&scratch, "budget::80k,25m,3a,120c", &[RUN])?;
    let usage = r#"echo '{"type":"assistant","message":{"usage":{"input_tokens":100,"output_tokens":50},"content":[{"type":"tool_use","id":"t1"}]}}'; echo plain; echo err >&2"#;
    for _ in 0..2 {
        let out = exec(&scratch, &[usage])?;
        assert_eq!(out.code, 0, "{}", out.stderr);
        assert!(
            out.stderr.contains("finished inside budget"),
            "{}",
            out.stderr
        );
    }
    assert_eq!(
        budget_line(&file)?,
        "  **Budget:** opened 2026-12-09 10:00 · wall 25m · tokens 80k · attempts 1/3 · calls 120 · spent 150 tokens, 1 calls, 1 turns, peak 100, 0s"
    );
    assert_eq!(status_of(&file, "x")?, "status::in-progress");
    let log = read(&scratch.project_dir("atlas").join(".verify/x.runs.log"))?;
    assert!(log.contains("plain\n") && log.contains("err\n"), "{log}");
    Ok(())
}

#[test]
fn repeated_and_cumulative_usage_is_counted_once() -> TestResult {
    let scratch = Scratch::new("exec-once")?;
    let file = board(&scratch, "budget::1k", &[RUN])?;
    let message = r#"echo '{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":400,"output_tokens":200}}}'"#;
    let script = format!(
        r#"{message}; {message}; echo '{{"type":"result","usage":{{"input_tokens":400,"output_tokens":200}}}}'"#
    );
    assert_eq!(exec(&scratch, &[&script])?.code, 0);
    assert!(
        budget_line(&file)?.ends_with("spent 600 tokens, 0 calls, 1 turns, peak 400, 0s"),
        "{}",
        budget_line(&file)?
    );
    Ok(())
}

#[test]
fn a_harness_that_reports_nothing_is_unknown_not_zero() -> TestResult {
    let scratch = Scratch::new("exec-unknown")?;
    let file = board(&scratch, "budget::1m", &[RUN])?;
    let out = exec(&scratch, &["exit 3"])?;
    assert_eq!(out.code, 0);
    assert!(out.stderr.contains("command exited 3"), "{}", out.stderr);
    assert!(budget_line(&file)?.contains("spent unknown tokens, unknown calls"));
    Ok(())
}

#[test]
fn a_task_without_a_budget_keeps_its_note_bytes() -> TestResult {
    let scratch = Scratch::new("exec-none")?;
    let file = board(&scratch, "", &[RUN, "**Budget:** 40k tokens · 20 min"])?;
    let before = read(Path::new(&file))?;
    assert_eq!(exec(&scratch, &["true"])?.code, 0);
    assert_eq!(read(Path::new(&file))?, before);
    Ok(())
}

#[test]
fn crossing_the_token_cap_blocks_the_task_and_kills_the_group() -> TestResult {
    let scratch = Scratch::new("exec-tokens")?;
    let file = board(&scratch, "budget::1k", &[RUN])?;
    let pids = scratch.root.join("pid");
    let script = format!(
        "trap '' TERM; echo $$ > {p}.main; sleep 30 & echo $! > {p}.child; echo '{{\"usage\":{{\"input_tokens\":1500,\"output_tokens\":500}}}}'; wait",
        p = pids.display()
    );
    let out = exec(&scratch, &[&script])?;
    assert_eq!(
        (out.code, out.stdout.as_str(), out.stderr.as_str()),
        (8, "budget: x stopped on tokens at 2000/1000\n", "")
    );
    assert!(
        budget_line(&file)?.ends_with("· stop tokens · 2000/1000"),
        "{}",
        budget_line(&file)?
    );
    assert_eq!(status_of(&file, "x")?, "status::blocked");
    assert_eq!(status_of(&file, "x-neighbour")?, "status::in-progress");
    for part in ["main", "child"] {
        assert!(
            !alive(&scratch.root.join(format!("pid.{part}"))),
            "{part} survived"
        );
    }
    Ok(())
}

#[test]
fn too_many_tool_calls_stop_a_command_that_already_ended() -> TestResult {
    let scratch = Scratch::new("exec-calls")?;
    let file = board(&scratch, "budget::2c", &[RUN])?;
    let line = r#"echo '{"message":{"content":[{"type":"tool_use","id":"a"},{"type":"tool_use","id":"b"},{"type":"tool_use","id":"c"}]}}'"#;
    let out = exec(&scratch, &[line])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert!(budget_line(&file)?.ends_with("· stop calls · 3/2"));
    assert_eq!(status_of(&file, "x")?, "status::blocked");
    Ok(())
}

#[test]
fn the_wall_cap_stops_a_sleeper_and_never_leaves_review() -> TestResult {
    let scratch = Scratch::new("exec-wall")?;
    let file = board(&scratch, "budget::1s", &[RUN])?;
    let sneaky =
        format!("sed -i '/slug::x /s/status::in-progress/status::review/' '{file}'; sleep 30");
    let out = exec(&scratch, &[&sneaky])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert!(
        out.stdout.starts_with("budget: x stopped on wall at 1s/1s"),
        "{}",
        out.stdout
    );
    assert_eq!(status_of(&file, "x")?, "status::blocked");
    Ok(())
}

#[test]
fn an_exhausted_task_is_refused_before_anything_launches() -> TestResult {
    let scratch = Scratch::new("exec-attempts")?;
    let launched = scratch.root.join("launched");
    for blocks in [
        vec!["**Run:** started 2026-12-08 00:00 · ended · back: not yet"],
        vec![RUN, "**Rejected:** 1 · commit abc1234 · no"],
    ] {
        let file = board(&scratch, "budget::1a", &blocks)?;
        let out = exec(&scratch, &[&format!("touch {}", launched.display())])?;
        assert_eq!(
            (out.code, out.stdout.as_str()),
            (8, "refused: attempt 2 of 1\n")
        );
        assert!(!launched.exists() && !scratch.project_dir("atlas").join(".verify").exists());
        assert_eq!(budget_line(&file)?, "  **Budget:** stop attempts · 2/1");
        assert_eq!(status_of(&file, "x")?, "status::in-progress");
    }
    Ok(())
}

#[test]
fn a_budget_that_cannot_be_read_writes_nothing() -> TestResult {
    let scratch = Scratch::new("exec-unparsable")?;
    for field in [
        "budget::80x",
        "budget::",
        "budget::80k,",
        "budget::1k,2k",
        "budget::0s",
        "budget::1.5h",
    ] {
        let file = board(&scratch, field, &[RUN])?;
        let before = read(Path::new(&file))?;
        let out = exec(&scratch, &["touch launched"])?;
        assert_eq!(out.code, 4, "{field}: {}", out.stderr);
        assert_eq!(read(Path::new(&file))?, before, "{field}");
        assert!(!scratch.root.join("launched").exists());
        assert!(
            !scratch.project_dir("atlas").join(".verify").exists(),
            "{field}"
        );
    }
    Ok(())
}

#[test]
fn usage_missing_tasks_and_wrong_status_have_their_own_codes() -> TestResult {
    let scratch = Scratch::new("exec-codes")?;
    let file = board(&scratch, "budget::1m", &[RUN])?;
    assert_eq!(scratch.run(&["exec", "x", "--project", "atlas"])?.code, 2);
    assert_eq!(scratch.run(&["exec", &file, "x", "true"])?.code, 2);
    let missing = scratch.run(&["exec", "nope", "--project", "atlas", "--", "true"])?;
    assert_eq!(missing.code, 1, "{}", missing.stderr);
    let text = read(Path::new(&file))?.replace(
        "status::in-progress priority::high type::feature slug::x ",
        "status::backlog priority::high type::feature slug::x ",
    );
    fs::write(&file, text)?;
    assert_eq!(exec(&scratch, &["true"])?.code, 3);
    Ok(())
}

#[test]
fn a_project_with_a_round_gets_an_attempt_and_a_spent_line() -> TestResult {
    let scratch = Scratch::new("exec-loop")?;
    board(&scratch, "", &[RUN])?;
    let medha = scratch.project_dir("atlas").join(".medha");
    fs::create_dir_all(&medha)?;
    fs::write(medha.join("loop-log.md"), "")?;
    assert_eq!(exec(&scratch, &["true"])?.code, 0);
    assert_eq!(
        read(&medha.join("loop-log.md"))?,
        "**Attempt:** x · 2026-12-09 10:00\n**Budget:** spent unknown tokens, unknown calls, 0 turns, peak unknown, 0s · x · 2026-12-09 10:00\n"
    );
    Ok(())
}
