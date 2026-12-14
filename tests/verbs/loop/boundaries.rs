use std::fs;

use super::{contract, looped, world};
use crate::common::{Scratch, TestResult};

fn with_boundaries(tag: &str, lines: &str) -> Result<Scratch, Box<dyn std::error::Error>> {
    let (scratch, _) = world(tag)?;
    let file = scratch.project_dir("atlas").join("loop.md");
    let text = contract("0", "up", "400k").replace(
        "gates: [plan, review]\n",
        &format!("gates: [plan, review]\n{lines}"),
    );
    fs::write(&file, text)?;
    Ok(scratch)
}

#[test]
fn the_contract_prints_every_boundary_in_order() -> TestResult {
    let scratch = with_boundaries(
        "loop-boundaries",
        "boundary: only src/** changes enforcement: touch\n\
         boundary: no new dependencies enforcement: wish\n",
    )?;
    let out = looped(&scratch, &["contract", "--project", "atlas"])?;
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "kpi cat kpi.txt --direction up\n\
         boundary: only src/** changes enforcement: touch\n\
         boundary: no new dependencies enforcement: wish\n"
    );
    Ok(())
}

#[test]
fn an_unknown_enforcement_is_a_contract_error_at_its_line() -> TestResult {
    let scratch = with_boundaries(
        "loop-unknown-enforcement",
        "boundary: no audit log enforcement: audit\n",
    )?;
    let out = looped(&scratch, &["contract", "--project", "atlas"])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(
        out.stderr.contains(":7: boundary enforcement \"audit\""),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr
            .contains("is not one of touch, denied, receipt, baseline, verify, lock (or wish)"),
        "{}",
        out.stderr
    );
    Ok(())
}

#[test]
fn an_entry_without_enforcement_is_a_contract_error() -> TestResult {
    let scratch = with_boundaries("loop-no-enforcement", "boundary: no new dependencies\n")?;
    let out = looped(&scratch, &["contract", "--project", "atlas"])?;
    assert_eq!(out.code, 4, "{}", out.stderr);
    assert!(
        out.stderr
            .contains("boundary: expected <text> enforcement: <check|wish>"),
        "{}",
        out.stderr
    );
    Ok(())
}
