//! Failure classes of the atomic writer and their exit-code mapping.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::error::MedhaError;
use crate::exit;

/// Windows `ERROR_NOT_SAME_DEVICE`.
const WIN_NOT_SAME_DEVICE: i32 = 17;
/// Windows `ERROR_DISK_FULL`.
const WIN_DISK_FULL: i32 = 112;
/// Windows `ERROR_HANDLE_DISK_FULL`.
const WIN_HANDLE_DISK_FULL: i32 = 39;

/// The step of the write pipeline an I/O error came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteStage {
    ValidatePath,
    CreateTemp,
    Write,
    Flush,
    SyncFile,
    PreserveMetadata,
    CheckExpected,
    Rename,
    SyncParentDir,
}

impl fmt::Display for WriteStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            WriteStage::ValidatePath => "validate path",
            WriteStage::CreateTemp => "create temp",
            WriteStage::Write => "write",
            WriteStage::Flush => "flush",
            WriteStage::SyncFile => "sync file",
            WriteStage::PreserveMetadata => "preserve metadata",
            WriteStage::CheckExpected => "check expected",
            WriteStage::Rename => "rename",
            WriteStage::SyncParentDir => "sync parent directory",
        })
    }
}

/// Why an atomic write did not (fully) land.
///
/// Every variant except [`AtomicWriteError::PostRenameSync`] guarantees the
/// target is exactly as it was before the call.
#[derive(Debug, Clone, Error)]
pub enum AtomicWriteError {
    #[error("invalid path {}: {reason}", path.display())]
    InvalidPath { path: PathBuf, reason: String },
    #[error("disk full ({stage}) writing {}: {message}; target unchanged", path.display())]
    DiskFull {
        path: PathBuf,
        stage: WriteStage,
        message: String,
    },
    #[error("permission denied ({stage}) writing {}: {message}; target unchanged", path.display())]
    PermissionDenied {
        path: PathBuf,
        stage: WriteStage,
        message: String,
    },
    #[error("cannot replace {} across devices: {message}; target unchanged", path.display())]
    CrossDevice { path: PathBuf, message: String },
    #[error(
        "{} stayed locked by another process after {attempts} attempts: {message}; target unchanged",
        path.display()
    )]
    SharingViolation {
        path: PathBuf,
        attempts: u32,
        message: String,
    },
    #[error("{} changed underneath us: {detail}; target left as found", path.display())]
    TargetModified { path: PathBuf, detail: String },
    #[error(
        "{} was replaced, but syncing parent directory {} failed: {message}",
        path.display(),
        parent.display()
    )]
    PostRenameSync {
        path: PathBuf,
        parent: PathBuf,
        message: String,
    },
    #[error("i/o error ({stage}) writing {}: {message}; target unchanged", path.display())]
    Io {
        path: PathBuf,
        stage: WriteStage,
        message: String,
    },
}

impl AtomicWriteError {
    /// The process exit code for this failure (`docs/guardrails.md`).
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        match self {
            AtomicWriteError::InvalidPath { .. } => exit::USAGE,
            AtomicWriteError::TargetModified { .. } => exit::CONFLICT,
            AtomicWriteError::DiskFull { .. }
            | AtomicWriteError::PermissionDenied { .. }
            | AtomicWriteError::CrossDevice { .. }
            | AtomicWriteError::SharingViolation { .. }
            | AtomicWriteError::PostRenameSync { .. }
            | AtomicWriteError::Io { .. } => exit::FAILURE,
        }
    }

    /// True when the new bytes are already live at the target despite the error.
    #[must_use]
    pub fn target_was_updated(&self) -> bool {
        matches!(self, AtomicWriteError::PostRenameSync { .. })
    }
}

impl From<AtomicWriteError> for MedhaError {
    fn from(err: AtomicWriteError) -> Self {
        let message = err.to_string();
        match err {
            AtomicWriteError::InvalidPath { .. } => MedhaError::Usage(message),
            AtomicWriteError::TargetModified { .. } => MedhaError::Conflict(message),
            AtomicWriteError::DiskFull { .. }
            | AtomicWriteError::PermissionDenied { .. }
            | AtomicWriteError::CrossDevice { .. }
            | AtomicWriteError::SharingViolation { .. }
            | AtomicWriteError::PostRenameSync { .. }
            | AtomicWriteError::Io { .. } => MedhaError::Failure(message),
        }
    }
}

/// Sort an OS error from `stage` into the matching [`AtomicWriteError`].
#[must_use]
pub fn classify_io_error(path: &Path, stage: WriteStage, err: io::Error) -> AtomicWriteError {
    let path = path.to_path_buf();
    let message = err.to_string();
    // The raw Windows codes collide with unrelated errno values on Unix
    // (112 is EHOSTDOWN, 39 is ENOTEMPTY, 17 is EEXIST), so gate them.
    let raw = if cfg!(windows) {
        err.raw_os_error()
    } else {
        None
    };
    if matches!(raw, Some(WIN_DISK_FULL | WIN_HANDLE_DISK_FULL))
        || matches!(
            err.kind(),
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
        )
    {
        return AtomicWriteError::DiskFull {
            path,
            stage,
            message,
        };
    }
    if raw == Some(WIN_NOT_SAME_DEVICE) || err.kind() == io::ErrorKind::CrossesDevices {
        return AtomicWriteError::CrossDevice { path, message };
    }
    match err.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            AtomicWriteError::PermissionDenied {
                path,
                stage,
                message,
            }
        }
        io::ErrorKind::IsADirectory => AtomicWriteError::InvalidPath {
            path,
            reason: "target path is a directory".to_owned(),
        },
        io::ErrorKind::NotADirectory => AtomicWriteError::InvalidPath {
            path,
            reason: "a path component is not a directory".to_owned(),
        },
        _ => AtomicWriteError::Io {
            path,
            stage,
            message,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(stage: WriteStage, kind: io::ErrorKind) -> AtomicWriteError {
        classify_io_error(Path::new("p.md"), stage, io::Error::new(kind, "boom"))
    }

    #[test]
    fn kinds_map_to_variants_and_exit_codes() {
        let cases = [
            (io::ErrorKind::StorageFull, 1),
            (io::ErrorKind::QuotaExceeded, 1),
            (io::ErrorKind::PermissionDenied, 1),
            (io::ErrorKind::ReadOnlyFilesystem, 1),
            (io::ErrorKind::CrossesDevices, 1),
            (io::ErrorKind::IsADirectory, 2),
            (io::ErrorKind::NotADirectory, 2),
            (io::ErrorKind::Other, 1),
        ];
        for (kind, code) in cases {
            let err = sample(WriteStage::Write, kind);
            assert_eq!(err.exit_code(), code, "{kind:?}");
            assert_eq!(MedhaError::from(err).code(), code, "{kind:?}");
        }
    }

    #[test]
    fn only_post_rename_sync_reports_target_updated() {
        let sync = AtomicWriteError::PostRenameSync {
            path: "a".into(),
            parent: ".".into(),
            message: "eio".into(),
        };
        assert!(sync.target_was_updated());
        assert!(sync.to_string().contains("was replaced"));
        assert!(!sample(WriteStage::Rename, io::ErrorKind::Other).target_was_updated());
    }

    #[test]
    fn target_modified_is_a_conflict() {
        let err = AtomicWriteError::TargetModified {
            path: "a".into(),
            detail: "changed".into(),
        };
        assert_eq!(err.exit_code(), exit::CONFLICT);
        assert_eq!(MedhaError::from(err).kind(), "conflict");
    }
}
