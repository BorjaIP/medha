//! Step 1 and step 5: validate the target path before any mutation, and
//! re-check it right before the rename.

use std::fs::{self, Metadata};
use std::io;
use std::path::Path;

use super::error::{AtomicWriteError, WriteStage, classify_io_error};
use super::write::ExpectedTarget;

/// Step 1. Returns the parent directory, whether the target exists, and its
/// metadata (followed through symlinks, `None` when unavailable).
pub(super) fn validate_target(
    path: &Path,
) -> Result<(&Path, bool, Option<Metadata>), AtomicWriteError> {
    let invalid = |reason: &str| AtomicWriteError::InvalidPath {
        path: path.to_path_buf(),
        reason: reason.to_owned(),
    };
    if path.as_os_str().as_encoded_bytes().contains(&0) {
        return Err(invalid("path contains NUL byte"));
    }
    if path.file_name().is_none() {
        return Err(invalid("path has no file name"));
    }
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        Some(_) => Path::new("."),
        None => return Err(invalid("path has no file name")),
    };
    match fs::metadata(parent) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(invalid("parent path is not a directory")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Err(invalid("parent directory does not exist"));
        }
        Err(err) => return Err(classify_io_error(path, WriteStage::ValidatePath, err)),
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Err(invalid("target path is a directory")),
        Ok(_) => Ok((parent, true, fs::metadata(path).ok())),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok((parent, false, None)),
        Err(err) => Err(classify_io_error(path, WriteStage::ValidatePath, err)),
    }
}

/// A create-only write found a file at `path`.
pub(super) fn target_created(path: &Path) -> AtomicWriteError {
    AtomicWriteError::TargetModified {
        path: path.to_path_buf(),
        detail: "target file was created before rename".to_owned(),
    }
}

/// Step 5.
pub(super) fn check_expected(
    path: &Path,
    expected: ExpectedTarget<'_>,
) -> Result<(), AtomicWriteError> {
    let modified = |detail: &str| AtomicWriteError::TargetModified {
        path: path.to_path_buf(),
        detail: detail.to_owned(),
    };
    let stage = WriteStage::CheckExpected;
    match expected {
        ExpectedTarget::Any => Ok(()),
        ExpectedTarget::MustNotExist => match path.try_exists() {
            Ok(true) => Err(target_created(path)),
            Ok(false) => Ok(()),
            Err(err) => Err(classify_io_error(path, stage, err)),
        },
        ExpectedTarget::ExactBytes(want) => match fs::read(path) {
            Ok(current) if current == want => Ok(()),
            Ok(_) => Err(modified("target file contents changed before rename")),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                Err(modified("target file was removed before rename"))
            }
            Err(err) => Err(classify_io_error(path, stage, err)),
        },
    }
}
