use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use crate::budget::parse_budget;
use crate::cli::Cli;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::verbs::{commit, read_snapshot};

pub(super) fn record_spend(
    dir: &Path,
    options: &LockOptions,
    env: &dyn Fn(&str) -> Option<OsString>,
    line: &str,
) -> Option<String> {
    match lock::acquire_with(dir, options, env) {
        Ok(_guard) => crate::verbs::loop_record(dir, line),
        Err(err) => Some(format!("medha: warning: {err}: {line}\n")),
    }
}

const CLOSE_LOCK_SECS: u64 = 60;

pub(super) fn raw_caps(line: &str) -> (Option<String>, Option<String>) {
    let (mut tokens, mut wall) = (None, None);
    for value in line
        .split([' ', '\t', '\r'])
        .filter_map(|token| token.strip_prefix("budget::"))
    {
        for item in value.split(',') {
            if let Ok(budget) = parse_budget(item) {
                if budget.tokens.is_some() {
                    tokens = Some(item.to_owned());
                }
                if budget.wall.is_some() {
                    wall = Some(item.to_owned());
                }
            }
        }
    }
    (tokens, wall)
}

pub(super) fn write_budget(
    file: &Path,
    before: &[u8],
    slug: &str,
    value: &str,
    blocked: bool,
) -> Result<(), MedhaError> {
    let mut doc = Document::from_bytes(before)?;
    doc.upsert_block(slug, BlockKind::Budget, value)?;
    if blocked && doc.require_task(slug)?.status() != Some("done") {
        doc.set_status(slug, "blocked")?;
    }
    commit(file, doc.render_bytes(), Some(before))
}

fn one_line(value: &str) -> String {
    value
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn write_optimizing(
    file: &Path,
    project_dir: &Path,
    slug: &str,
    value: &str,
    cli: &Cli,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), MedhaError> {
    let mut options = LockOptions::from_env(env, cli.wait.as_deref())?;
    if cli.wait.is_none() && env(lock::ENV_LOCK_TIMEOUT).is_none() {
        options.timeout = Duration::from_secs(CLOSE_LOCK_SECS);
    }
    let _guard = lock::acquire_with(project_dir, &options, env)?;
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    doc.append_block(slug, BlockKind::Optimizing, &one_line(value))?;
    commit(file, doc.render_bytes(), Some(&before))
}

pub(super) fn close(
    file: &Path,
    project_dir: &Path,
    slug: &str,
    value: &str,
    blocked: bool,
    cli: &Cli,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), MedhaError> {
    let mut options = LockOptions::from_env(env, cli.wait.as_deref())?;
    if cli.wait.is_none() && env(lock::ENV_LOCK_TIMEOUT).is_none() {
        options.timeout = Duration::from_secs(CLOSE_LOCK_SECS);
    }
    let _guard = lock::acquire_with(project_dir, &options, env)?;
    let before = read_snapshot(file)?;
    write_budget(file, &before, slug, value, blocked)
}
