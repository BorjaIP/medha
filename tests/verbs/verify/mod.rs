use std::fs;
use std::path::PathBuf;

use crate::common::{Out, Scratch, note, task};

mod bytes;
mod checkout;
mod refusals;
mod run;
mod trace;

const RUNNING: &str = "owner::agent status::in-progress priority::high type::feature slug::wire-it";

fn board(
    scratch: &Scratch,
    command: &str,
    tasks: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let file = scratch.project("atlas", &note("atlas", "", tasks))?;
    fs::write(
        scratch.project_dir("atlas").join("verify.md"),
        format!("written-by: me\ncommand: {command}\n"),
    )?;
    Ok(file)
}

fn verify(scratch: &Scratch, extra: &[&str]) -> Result<Out, Box<dyn std::error::Error>> {
    let mut args = vec!["verify", "wire-it", "--project", "atlas"];
    args.extend(extra);
    scratch.run(&args)
}

fn running(blocks: &[&str]) -> String {
    // a red baseline: without one the receipt proves nothing (-50)
    let baseline = "**Baseline:** red · exit 1 · no-git · 2026-12-09 09:00 · `false`";
    task(RUNNING, &[&[baseline], blocks].concat())
}
