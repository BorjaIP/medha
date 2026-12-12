use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use crate::cli::Cli;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::verbs::{commit, read_snapshot};

/// The command is over, so waiting longer for a busy vault costs nothing.
const CLOSE_LOCK_SECS: u64 = 60;

/// Replace the task's **Budget:** line and, for a stop, move it to `blocked`.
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

/// Take the lock again, read the file as it is now, and write the Budget line: a note edited
/// while the command ran keeps that edit.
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
