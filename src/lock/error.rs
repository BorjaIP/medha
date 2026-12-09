//! `LockError`: every way taking the vault lock can fail, and its exit code.

use std::path::PathBuf;

use thiserror::Error;

use crate::error::MedhaError;
use crate::exit;

/// One variant per row of the lock error table. Every payload is plain data
/// (`String`, `PathBuf`) so the error is `Clone`; `std::io::Error` is
/// flattened into `reason`.
///
/// A field called `source` would be read by `thiserror` as the error source,
/// so the origin of a bad timeout is named `origin`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LockError {
    /// Exit 3: the lock stayed contended past `--wait` / `MEDHA_LOCK_TIMEOUT`.
    #[error(
        "lock timed out after {timeout_secs}s: {} ({holder_summary}); retry or raise --wait / MEDHA_LOCK_TIMEOUT",
        path.display()
    )]
    Timeout {
        path: PathBuf,
        timeout_secs: u64,
        holder_summary: String,
    },
    /// Exit 2: the target is missing, cannot be resolved, or is not a directory.
    #[error("not a directory: {} ({reason})", path.display())]
    InvalidPath { path: PathBuf, reason: String },
    /// Exit 2: `--wait` or `MEDHA_LOCK_TIMEOUT` is not a whole number of seconds.
    #[error("invalid {origin}: {value}")]
    InvalidTimeout { origin: &'static str, value: String },
    /// Exit 2: `MEDHA_LOCK_BACKEND` is not `auto`, `advisory` or `excl`.
    #[error("invalid MEDHA_LOCK_BACKEND: {value} (expected auto, advisory or excl)")]
    InvalidBackend { value: String },
    /// Exit 2: no state directory can be derived from the environment.
    #[error("cannot resolve the lock directory: {reason}")]
    LockDirUnresolvable { reason: String },
    /// Exit 2: the lock directory would be replicated by a sync tool.
    #[error(
        "refusing lock directory {}: {reason}; keep MEDHA_LOCK_DIR machine-local",
        lock_dir.display()
    )]
    LockDirInSyncedFolder { lock_dir: PathBuf, reason: String },
    /// Exit 2: the lock directory or the lock file cannot be created or opened.
    #[error("cannot use lock directory {}: {reason}", lock_dir.display())]
    LockDirUnwritable { lock_dir: PathBuf, reason: String },
    /// Exit 1: `MEDHA_LOCK_BACKEND=advisory` on a filesystem without advisory locks.
    #[error(
        "advisory file locks are unsupported on {} ({reason}); use MEDHA_LOCK_BACKEND=auto or excl",
        path.display()
    )]
    AdvisoryUnsupported { path: PathBuf, reason: String },
    /// Exit 1: an unexpected I/O failure, or the child could not be started.
    #[error("{}: {reason}", path.display())]
    Io { path: PathBuf, reason: String },
    /// Exit 130: SIGINT, SIGTERM or SIGHUP arrived while waiting or holding.
    #[error("interrupted while {context}")]
    Interrupted { context: String },
}

impl LockError {
    /// The process exit code for this failure, from the table in `exit`.
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        match self {
            LockError::Timeout { .. } => exit::CONFLICT,
            LockError::InvalidPath { .. }
            | LockError::InvalidTimeout { .. }
            | LockError::InvalidBackend { .. }
            | LockError::LockDirUnresolvable { .. }
            | LockError::LockDirInSyncedFolder { .. }
            | LockError::LockDirUnwritable { .. } => exit::USAGE,
            LockError::AdvisoryUnsupported { .. } | LockError::Io { .. } => exit::FAILURE,
            LockError::Interrupted { .. } => exit::INTERRUPTED,
        }
    }

    /// `Io` from an `std::io::Error` raised while touching `path`.
    pub(crate) fn io(path: impl Into<PathBuf>, err: &std::io::Error) -> Self {
        LockError::Io {
            path: path.into(),
            reason: err.to_string(),
        }
    }
}

impl From<LockError> for MedhaError {
    fn from(err: LockError) -> Self {
        let message = err.to_string();
        match err.exit_code() {
            exit::CONFLICT => MedhaError::Conflict(message),
            exit::USAGE => MedhaError::Usage(message),
            exit::INTERRUPTED => MedhaError::Interrupted(message),
            _ => MedhaError::Failure(message),
        }
    }
}
