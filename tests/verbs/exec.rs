use std::fs;
use std::path::PathBuf;

use crate::common::{Out, Scratch, TestResult, note, read, task};

const RUNNING: &str = "owner::agent status::in-progress priority::high type::feature slug::x";
const USAGE: &str = r#"{"type":"assistant","message":{"usage":{"input_tokens":100,"output_tokens":50},"content":[{"type":"tool_use","id":"t1"}]}}"#;

fn board(
    scratch: &Scratch,
    fields: &str,
    blocks: &[&str],
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    scratch.project("atlas", &note("atlas", "", &task(fields, blocks)))
}

fn exec(scratch: &Scratch, command: &[&str]) -> Result<Out, Box<dyn std::error::Error>> {
    let file = scratch
        .project_dir("atlas")
        .join("project.md")
        .display()
        .to_string();
    let mut args = vec!["exec", file.as_str(), "x", "--"];
    args.extend(command);
    scratch.run(&args)
}

fn harness(scratch: &Scratch, body: &str) -> Result<String, Box<dyn std::error::Error>> {
    let path = scratch.root.join("harness.sh");
    fs::write(&path, format!("#!/usr/bin/env bash\n{body}"))?;
    Ok(path.display().to_string())
}

#[test]
fn a_run_inside_every_cap_records_what_it_spent() -> TestResult {
    let scratch = Scratch::new("exec-inside")?;
    let file = board(
        &scratch,
        &format!("{RUNNING} budget::80k,25m,3a,120c"),
        &["**Title:** x"],
    )?;
    let script = harness(
        &scratch,
        &format!("echo '{USAGE}'\necho plain stdout\necho plain stderr >&2\n"),
    )?;
    let out = exec(&scratch, &["bash", &script])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("x finished inside budget in 0s (command exited 0, log .verify/x.runs.log)"),
        "{}",
        out.stderr
    );
    let text = read(&file)?;
    assert!(
        text.contains(
            "  **Budget:** opened 2026-12-09 10:00 · wall 25m · tokens 80k · attempts 1/3 · calls 120 · spent 150 tokens, 1 calls, 0s\n"
        ),
        "{text}"
    );
    assert!(text.contains("status::in-progress"), "{text}");
    let log = read(
        &scratch
            .project_dir("atlas")
            .join(".verify")
            .join("x.runs.log"),
    )?;
    assert!(
        log.starts_with(
            "--- opened 2026-12-09 10:00 · wall 25m · tokens 80k · attempts 1/3 · calls 120\n"
        ),
        "{log}"
    );
    assert!(
        log.contains("plain stdout\n") && log.contains("plain stderr\n"),
        "{log}"
    );
    assert_eq!(exec(&scratch, &["bash", &script])?.code, 0);
    assert_eq!(read(&file)?.matches("**Budget:**").count(), 1);
    Ok(())
}

#[test]
fn a_harness_that_reports_no_usage_is_unknown_not_zero() -> TestResult {
    let scratch = Scratch::new("exec-unknown")?;
    let file = board(
        &scratch,
        "owner::agent status::in-progress priority::low type::chore slug::x budget::1m",
        &["**Title:** x"],
    )?;
    let out = exec(&scratch, &["echo hi"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        read(&file)?.contains("· spent unknown tokens, unknown calls, 0s\n"),
        "{}",
        read(&file)?
    );
    assert!(
        read(
            &scratch
                .project_dir("atlas")
                .join(".verify")
                .join("x.runs.log")
        )?
        .ends_with("hi\n")
    );
    Ok(())
}

#[test]
fn crossing_the_token_cap_stops_the_run_and_blocks_the_task() -> TestResult {
    let scratch = Scratch::new("exec-tokens")?;
    let text = [
        task(&format!("{RUNNING} budget::1k"), &["**Title:** x"]),
        task(
            "owner::agent status::in-progress priority::high type::feature slug::x-neighbour",
            &["**Title:** neighbour"],
        ),
    ]
    .concat();
    let file = scratch.project("atlas", &note("atlas", "", &text))?;
    let script = harness(
        &scratch,
        &format!(
            "echo '{}'\n",
            r#"{"usage":{"input_tokens":1500,"output_tokens":500}}"#
        ),
    )?;
    let out = exec(&scratch, &["bash", &script])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert_eq!(out.stdout, "budget: x stopped on tokens at 2000/1000\n");
    let text = read(&file)?;
    assert!(
        text.contains(
            "  **Budget:** opened 2026-12-09 10:00 · tokens 1k · stop tokens · 2000/1000\n"
        ),
        "{text}"
    );
    assert!(text.contains("status::blocked priority::high"), "{text}");
    assert!(!text.contains("status::review"), "{text}");
    Ok(())
}

#[test]
fn calls_over_the_cap_stop_a_command_that_already_ended() -> TestResult {
    let scratch = Scratch::new("exec-calls")?;
    let file = board(
        &scratch,
        "owner::agent status::in-progress priority::high type::feature slug::x budget::2c",
        &["**Title:** x"],
    )?;
    let script = harness(
        &scratch,
        &format!(
            "echo '{}'\n",
            r#"{"message":{"content":[{"type":"tool_use","id":"a"},{"type":"tool_use","id":"b"},{"type":"tool_use","id":"c"}]}}"#
        ),
    )?;
    let out = exec(&scratch, &["bash", &script])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert_eq!(out.stdout, "budget: x stopped on calls at 3/2\n");
    assert!(
        read(&file)?.contains("· stop calls · 3/2\n"),
        "{}",
        read(&file)?
    );
    Ok(())
}

#[test]
fn the_wall_cap_kills_the_command() -> TestResult {
    let scratch = Scratch::new("exec-wall")?;
    let file = board(
        &scratch,
        "owner::agent status::in-progress priority::high type::feature slug::x budget::1s",
        &["**Title:** x"],
    )?;
    let started = std::time::Instant::now();
    let out = exec(&scratch, &["sleep", "30"])?;
    assert!(
        started.elapsed().as_secs() < 20,
        "the command was not killed"
    );
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert_eq!(out.stdout, "budget: x stopped on wall at 1s/1s\n");
    assert!(read(&file)?.contains("· stop wall · "), "{}", read(&file)?);
    Ok(())
}

#[test]
fn an_exhausted_attempt_budget_launches_nothing() -> TestResult {
    let scratch = Scratch::new("exec-attempts")?;
    let file = board(
        &scratch,
        "owner::agent status::in-progress priority::high type::feature slug::x budget::1a",
        &[
            "**Title:** x",
            "**Run:** started 2026-12-08 00:00 · ended · back: no",
        ],
    )?;
    let out = exec(&scratch, &["true"])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert_eq!(out.stdout, "refused: attempt 2 of 1\n");
    let text = read(&file)?;
    assert!(
        text.contains("  **Budget:** stop attempts · 2/1\n"),
        "{text}"
    );
    assert!(text.contains("status::in-progress"), "{text}");
    assert!(!scratch.project_dir("atlas").join(".verify").exists());
    Ok(())
}

#[test]
fn the_turn_past_the_cap_stops_the_run_and_prints_the_range() -> TestResult {
    let scratch = Scratch::new("exec-turns")?;
    let text = [
        task(
            "owner::agent status::in-progress priority::high type::feature slug::x turns::12",
            &["**Title:** x"],
        ),
        task(
            "owner::agent status::in-progress priority::high type::feature slug::x-neighbour",
            &["**Title:** neighbour"],
        ),
    ]
    .concat();
    let file = scratch.project("atlas", &note("atlas", "", &text))?;
    let script = harness(
        &scratch,
        r#"for turn in 1 2 3 4 5 6 7 8 9 10 11 12 13; do
  printf '{"type":"assistant","message":{"id":"m%s","usage":{"input_tokens":10,"output_tokens":5}}}\n' "$turn"
done
sleep 10
"#,
    )?;
    let out = exec(&scratch, &["bash", &script])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "budget: x stopped on turns at 13/12 · range 1-12\n"
    );
    let text = read(&file)?;
    assert!(
        text.contains(
            "  **Budget:** opened 2026-12-09 10:00 · turns 12 · stop turns · 13/12 · range 1-12\n"
        ),
        "{text}"
    );
    assert!(text.contains("status::blocked priority::high"), "{text}");
    assert!(!text.contains("status::review"), "{text}");
    let log = read(
        &scratch
            .project_dir("atlas")
            .join(".verify")
            .join("x.runs.log"),
    )?;
    assert!(log.matches("\"id\":\"m").count() <= 13, "{log}");
    Ok(())
}

#[test]
fn the_peak_turn_names_the_tool_that_loaded_it() -> TestResult {
    let scratch = Scratch::new("exec-turn-size-peak")?;
    let file = board(
        &scratch,
        "owner::agent status::in-progress priority::high type::feature slug::x maxturn::1k",
        &["**Title:** x"],
    )?;
    let script = harness(
        &scratch,
        r#"echo '{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":100,"output_tokens":20},"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"rg --files"}}]}}'
echo '{"type":"assistant","message":{"id":"m2","usage":{"input_tokens":400,"cache_read_input_tokens":2000,"output_tokens":30},"content":[{"type":"tool_use","id":"t2","name":"Read","input":{"file_path":"/repo/src/lib.rs"}}]}}'
sleep 10
"#,
    )?;
    let out = exec(&scratch, &["bash", &script])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "budget: x stopped on turn-size at 2400/1000 · loaded by Read /repo/src/lib.rs\n"
    );
    let text = read(&file)?;
    assert!(
        text.contains(
            "  **Budget:** opened 2026-12-09 10:00 · maxturn 1k · stop turn-size · 2400/1000 · loaded by Read /repo/src/lib.rs\n"
        ),
        "{text}"
    );
    Ok(())
}

#[test]
fn a_peak_turn_without_a_tool_drops_the_loaded_by_suffix() -> TestResult {
    let scratch = Scratch::new("exec-turn-size")?;
    let file = board(
        &scratch,
        "owner::agent status::in-progress priority::high type::feature slug::x maxturn::1k",
        &["**Title:** x"],
    )?;
    let script = harness(
        &scratch,
        r#"echo '{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":100,"output_tokens":20},"content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/repo/src/lib.rs"}}]}}'
echo '{"type":"assistant","message":{"id":"m2","usage":{"input_tokens":400,"cache_read_input_tokens":2000,"output_tokens":30}}}'
sleep 10
"#,
    )?;
    let out = exec(&scratch, &["bash", &script])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert_eq!(out.stdout, "budget: x stopped on turn-size at 2400/1000\n");
    let text = read(&file)?;
    assert!(
        text.contains(
            "  **Budget:** opened 2026-12-09 10:00 · maxturn 1k · stop turn-size · 2400/1000\n"
        ),
        "{text}"
    );
    assert!(text.contains("status::blocked priority::high"), "{text}");
    assert!(!text.contains("status::review"), "{text}");
    Ok(())
}

#[test]
fn an_unreadable_turn_cap_launches_nothing() -> TestResult {
    for (field, want) in [
        ("turns::twelve", "turns:: cannot read"),
        ("maxturn::1m,2h", "maxturn:: cannot read"),
    ] {
        let scratch = Scratch::new(&format!("exec-turn-cap-{}", field.replace(':', "-")))?;
        let file = board(
            &scratch,
            &format!(
                "owner::agent status::in-progress priority::high type::feature slug::x {field}"
            ),
            &["**Title:** x"],
        )?;
        let before = fs::read(&file)?;
        let out = exec(&scratch, &["touch", "launched"])?;
        assert_eq!(out.code, 4, "{field}: {}", out.stderr);
        assert!(out.stderr.contains(want), "{field}: {}", out.stderr);
        assert_eq!(fs::read(&file)?, before);
        assert!(!scratch.project_dir("atlas").join(".verify").exists());
        assert!(!scratch.root.join("launched").exists());
    }
    Ok(())
}

#[test]
fn assistant_messages_without_usage_still_count_as_turns() -> TestResult {
    let scratch = Scratch::new("exec-turns-no-usage")?;
    let file = board(
        &scratch,
        "owner::agent status::in-progress priority::high type::feature slug::x turns::2",
        &["**Title:** x"],
    )?;
    let script = harness(
        &scratch,
        r#"for turn in 1 2 3; do
  printf '{"type":"assistant","message":{"id":"m%s","content":[]}}\n' "$turn"
done
sleep 10
"#,
    )?;
    let out = exec(&scratch, &["bash", &script])?;
    assert_eq!(out.code, 8, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "budget: x stopped on turns at 3/2 · range 1-2\n"
    );
    assert!(
        read(&file)?.contains("status::blocked priority::high"),
        "{}",
        read(&file)?
    );
    Ok(())
}

#[test]
fn an_unreadable_budget_writes_nothing() -> TestResult {
    let scratch = Scratch::new("exec-budget")?;
    let file = board(
        &scratch,
        "owner::agent status::in-progress priority::high type::feature slug::x budget::80x",
        &["**Title:** x"],
    )?;
    let before = fs::read(&file)?;
    let out = exec(&scratch, &["touch", "launched"])?;
    assert_eq!(out.code, 4);
    assert!(
        out.stderr.contains("budget:: cannot read"),
        "{}",
        out.stderr
    );
    assert_eq!(fs::read(&file)?, before);
    assert!(!scratch.project_dir("atlas").join(".verify").exists());
    assert!(!scratch.root.join("launched").exists());
    Ok(())
}

#[test]
fn refusals_have_their_own_exit_codes() -> TestResult {
    let scratch = Scratch::new("exec-refusals")?;
    let text = [
        task(RUNNING, &["**Title:** x"]),
        task(
            "owner::agent status::backlog priority::low type::chore slug::later",
            &["**Title:** Later"],
        ),
        task(
            "owner::agent priority::low type::chore slug::nostatus",
            &["**Title:** No status"],
        ),
    ]
    .concat();
    let file = scratch.project("atlas", &note("atlas", "", &text))?;
    let before = fs::read(&file)?;
    let out = scratch.run(&["exec", &file.display().to_string(), "x", "true"])?;
    assert_eq!(out.code, 2, "{}", out.stderr);
    for (slug, code, needle) in [
        ("missing", 1, "task missing not found in"),
        ("later", 3, "later is backlog, not in-progress"),
        (
            "nostatus",
            3,
            "nostatus is without status::, not in-progress",
        ),
        ("Not_Kebab", 2, "kebab-case"),
    ] {
        let out = scratch.run(&["exec", &file.display().to_string(), slug, "--", "true"])?;
        assert_eq!(out.code, code, "{slug}: {}", out.stderr);
        assert!(out.stderr.contains(needle), "{slug}: {}", out.stderr);
    }
    assert_eq!(fs::read(&file)?, before);
    assert!(!scratch.project_dir("atlas").join(".verify").exists());
    Ok(())
}

#[test]
fn the_round_log_records_the_launch_and_the_spend() -> TestResult {
    let scratch = Scratch::new("exec-loop")?;
    let _file = board(
        &scratch,
        "owner::agent status::in-progress priority::high type::feature slug::x budget::1m",
        &["**Title:** x"],
    )?;
    let script = harness(&scratch, &format!("echo '{USAGE}'\n"))?;
    assert_eq!(exec(&scratch, &["bash", &script])?.code, 0);
    assert!(!scratch.project_dir("atlas").join(".medha").exists());

    let round_dir = scratch.project_dir("atlas").join(".medha");
    fs::create_dir_all(&round_dir)?;
    let loop_log = round_dir.join("loop-log.md");
    fs::write(
        &loop_log,
        "**Round:** 1 · started 2026-12-09 09:00 · kpi 5\n",
    )?;
    assert_eq!(exec(&scratch, &["bash", &script])?.code, 0);
    let log = read(&loop_log)?;
    assert!(
        log.contains("**Attempt:** x · 2026-12-09 10:00 · wall 1m\n"),
        "{log}"
    );
    assert!(
        log.contains("**Budget:** spent 150 tokens, 1 calls, 0s · x · 2026-12-09 10:00\n"),
        "{log}"
    );
    Ok(())
}
