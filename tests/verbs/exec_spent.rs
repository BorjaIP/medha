use super::exec::{RUNNING, board, exec, harness};
use crate::common::{Scratch, TestResult, read};

const TWO_TURNS: &str = r#"echo '{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":100,"output_tokens":50},"content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/repo/src/lib.rs"}}]}}'
echo '{"type":"assistant","message":{"id":"m2","usage":{"input_tokens":0,"cache_read_input_tokens":900},"content":[]}}'
"#;

const NO_USAGE: &str = r#"for turn in 1 2; do
  printf '{"type":"assistant","message":{"id":"m%s","content":[]}}\n' "$turn"
done
"#;

#[test]
fn the_budget_line_carries_the_turns_and_the_peak() -> TestResult {
    let scratch = Scratch::new("exec-spent-equation")?;
    let file = board(
        &scratch,
        &format!("{RUNNING} budget::1m"),
        &["**Title:** x"],
    )?;
    let script = harness(&scratch, TWO_TURNS)?;
    let out = exec(&scratch, &["bash", &script])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains("  **Budget:** opened 2026-12-09 10:00 · wall 1m · spent 150 tokens, 1 calls, 2 turns, peak 900, 0s\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn a_stream_without_usage_leaves_turns_and_peak_unknown() -> TestResult {
    let scratch = Scratch::new("exec-spent-unknown")?;
    let file = board(
        &scratch,
        &format!("{RUNNING} budget::1m"),
        &["**Title:** x"],
    )?;
    let script = harness(&scratch, NO_USAGE)?;
    let out = exec(&scratch, &["bash", &script])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    let text = read(&file)?;
    assert!(
        text.contains("spent unknown tokens, unknown calls, 2 turns, peak unknown, 0s\n"),
        "{text}"
    );
    assert!(!text.contains("spent 0 tokens"), "{text}");
    Ok(())
}
