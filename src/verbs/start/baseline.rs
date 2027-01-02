use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::verify::contract::approval_changed;
use crate::verbs::{
    Ran, acceptance_command, command_trust, commit, git_output, read_snapshot, run_with_timeout,
    shell,
};

const MAX_BASELINE_SECS: u64 = 300;
const ENV_BASELINE_TIMEOUT: &str = "MEDHA_BASELINE_TIMEOUT";

pub(crate) fn baseline_timeout(env: &dyn Fn(&str) -> Option<OsString>) -> u64 {
    env(ENV_BASELINE_TIMEOUT)
        .and_then(|value| value.into_string().ok())
        .filter(|text| !text.is_empty() && !text.starts_with('0'))
        .filter(|text| text.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|text| text.parse::<u64>().ok())
        .map_or(MAX_BASELINE_SECS, |secs| secs.min(MAX_BASELINE_SECS))
}

pub(crate) fn measure_baseline(
    slug: &str,
    project_dir: &Path,
    dir: &Path,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
    stderr: &mut String,
    quiet: bool,
) -> String {
    let verify_md = project_dir.join("verify.md");
    if !verify_md.is_file() {
        return format!("skipped · no acceptance command · {now}");
    }
    let text = std::fs::read(&verify_md)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let commands = project_commands(&text);
    if commands.is_empty() {
        return format!("skipped · no acceptance command · {now}");
    }
    if command_trust(&text).is_err() {
        if approval_changed(&text) {
            return format!("skipped · approval does not match the command · {now}");
        }
        return format!("skipped · command not written by a person · {now}");
    }
    let dir = dir.to_path_buf();
    if !dir.is_dir() {
        return format!("skipped · repo not found · {now}");
    }
    let cap = baseline_timeout(env);
    let sha = git_output(&dir, &["rev-parse", "--short", "HEAD"])
        .filter(|sha| !sha.is_empty())
        .unwrap_or_else(|| "no-git".to_owned());
    let label = if commands.len() == 1 {
        commands[0].clone()
    } else {
        format!("{} checks", commands.len())
    };
    if !quiet {
        stderr.push_str(&format!(
            "medha: running the baseline of {slug} (up to {cap}s): {label}\n"
        ));
    }
    let mut code = 0;
    for line in &commands {
        let mut command = shell(line);
        command.current_dir(&dir);
        match run_with_timeout(command, Duration::from_secs(cap), false) {
            Ran::TimedOut => return format!("skipped · command exceeded {cap}s · {now}"),
            Ran::SpawnFailed => return format!("skipped · cannot start the command · {now}"),
            Ran::Exited { code: ran, .. } => {
                code = ran;
                if ran != 0 {
                    break;
                }
            }
        }
    }
    let colour = if code == 0 { "green" } else { "red" };
    let shown = label.replace('`', "'");
    format!("{colour} · exit {code} · {sha} · {now} · `{shown}`")
}

fn project_commands(text: &str) -> Vec<String> {
    if let Some(line) = acceptance_command(text) {
        return vec![line];
    }
    let items = crate::ledger::checks::project_lines(text);
    crate::ledger::checks::parse_all(&items)
        .unwrap_or_default()
        .into_iter()
        .filter(|check| check.kind == crate::ledger::checks::Kind::Command)
        .filter_map(|check| check.run)
        .collect()
}

pub(crate) fn write_baseline(file: &Path, slug: &str, baseline: &str) -> Result<(), MedhaError> {
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    if doc.upsert_block(slug, BlockKind::Baseline, baseline)? {
        commit(file, doc.render_bytes(), Some(&before))?;
    }
    Ok(())
}
