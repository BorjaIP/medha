//! `**Baseline:**`: what the acceptance command of `verify.md` said before the work.
//!
//! The command runs **outside** the vault lock and with a cap, and whatever goes wrong is
//! recorded as a fact rather than failing the start.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::{
    Ran, acceptance_command, command_trust, commit, git_output, read_snapshot, run_dir,
    run_with_timeout, shell,
};

/// The longest the acceptance command may run.
const MAX_BASELINE_SECS: u64 = 300;
/// Overrides the cap above, to a shorter one (tests).
const ENV_BASELINE_TIMEOUT: &str = "MEDHA_BASELINE_TIMEOUT";

pub(crate) fn baseline_timeout(env: &dyn Fn(&str) -> Option<OsString>) -> u64 {
    env(ENV_BASELINE_TIMEOUT)
        .and_then(|value| value.into_string().ok())
        .filter(|text| !text.is_empty() && !text.starts_with('0'))
        .filter(|text| text.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|text| text.parse::<u64>().ok())
        .map_or(MAX_BASELINE_SECS, |secs| secs.min(MAX_BASELINE_SECS))
}

/// Run the acceptance command and say what happened. Whatever goes wrong is a
/// fact to record, never a reason to fail the start.
pub(crate) fn measure_baseline(
    slug: &str,
    project_dir: &Path,
    doc: &Document,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
    stderr: &mut String,
    quiet: bool,
) -> String {
    let verify_md = project_dir.join("verify.md");
    if !verify_md.is_file() {
        return format!("skipped · no verify.md · {now}");
    }
    let text = std::fs::read(&verify_md)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let Some(command_line) = acceptance_command(&text) else {
        return format!("skipped · no command in verify.md · {now}");
    };
    if command_trust(&text).is_err() {
        return format!("skipped · command not written by a person · {now}");
    }
    let dir = run_dir(project_dir, doc);
    if !dir.is_dir() {
        return format!("skipped · repo not found · {now}");
    }
    let cap = baseline_timeout(env);
    let sha = git_output(&dir, &["rev-parse", "--short", "HEAD"])
        .filter(|sha| !sha.is_empty())
        .unwrap_or_else(|| "no-git".to_owned());
    if !quiet {
        stderr.push_str(&format!(
            "medha: running the baseline of {slug} (up to {cap}s): {command_line}\n"
        ));
    }
    let mut command = shell(&command_line);
    command.current_dir(&dir);
    match run_with_timeout(command, Duration::from_secs(cap), false) {
        Ran::TimedOut => format!("skipped · command exceeded {cap}s · {now}"),
        Ran::SpawnFailed => format!("skipped · cannot start the command · {now}"),
        Ran::Exited { code, .. } => {
            let colour = if code == 0 { "green" } else { "red" };
            let shown = command_line.replace('`', "'");
            format!("{colour} · exit {code} · {sha} · {now} · `{shown}`")
        }
    }
}

/// One `**Baseline:**` line in the task, replacing an older one. The file is
/// read again: it may have changed while the command ran.
pub(crate) fn write_baseline(file: &Path, slug: &str, baseline: &str) -> Result<(), MedhaError> {
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    if doc.upsert_block(slug, BlockKind::Baseline, baseline)? {
        commit(file, doc.render_bytes(), Some(&before))?;
    }
    Ok(())
}
