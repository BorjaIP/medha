use std::path::PathBuf;

use thiserror::Error;

use crate::error::MedhaError;
use crate::exit;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LockError {
    #[error(
        "lock timed out after {timeout_secs}s: {} (held by pid {holder}; remove the directory if that process is gone, or raise MEDHA_LOCK_TIMEOUT)",
        path.display()
    )]
    Timeout {
        path: PathBuf,
        timeout_secs: u64,
        holder: String,
    },
    #[error("not a directory: {} ({reason})", path.display())]
    InvalidPath { path: PathBuf, reason: String },
    #[error("invalid {origin}: {value}")]
    InvalidTimeout { origin: &'static str, value: String },
    #[error("cannot resolve the lock directory: {reason}")]
    LockDirUnresolvable { reason: String },
    #[error("cannot use lock directory {}: {reason}", lock_dir.display())]
    LockDirUnwritable { lock_dir: PathBuf, reason: String },
    #[error("{}: {reason}", path.display())]
    Io { path: PathBuf, reason: String },
    #[error("interrupted while {context}")]
    Interrupted { context: String },
}

impl LockError {
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        match self {
            LockError::Timeout { .. } => exit::CONFLICT,
            LockError::InvalidPath { .. }
            | LockError::InvalidTimeout { .. }
            | LockError::LockDirUnresolvable { .. }
            | LockError::LockDirUnwritable { .. } => exit::USAGE,
            LockError::Io { .. } => exit::FAILURE,
            LockError::Interrupted { .. } => exit::INTERRUPTED,
        }
    }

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
