//! What `medha exec` stops on when the command's own JSON reports it: tokens, calls, turns.

use std::fs;

use super::{RUNNING, board, exec, harness};
use crate::common::{Scratch, TestResult, note, read, task};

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
