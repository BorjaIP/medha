//! Unix helpers: mode and ownership carry-over, `rename(2)`, directory `fsync`.

use std::fs::{self, File, Metadata};
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
use std::path::Path;

use super::error::{AtomicWriteError, WriteStage, classify_io_error};

/// Give the open temp file the mode and owner of the file it will replace.
///
/// Works on the descriptor, not the path, so nothing can swap the file
/// between the check and the change. `fchown` runs before `fchmod` because a
/// later `fchown` would clear `S_ISUID` / `S_ISGID`.
///
/// # Errors
/// Any `fchown` / `fchmod` failure other than a non-root caller being unable
/// to hand the file to another user or group, which is best-effort.
pub(super) fn preserve_mode_and_ownership(file: &File, orig_meta: &Metadata) -> io::Result<()> {
    let uid = orig_meta.uid();
    let gid = orig_meta.gid();
    if let Err(err) = fchown(file, Some(uid), Some(gid)) {
        if err.kind() == io::ErrorKind::PermissionDenied {
            // A non-root caller cannot change the uid to another user; keep
            // the group if allowed and treat EPERM there as best-effort.
            if let Err(gid_err) = fchown(file, None, Some(gid))
                && gid_err.kind() != io::ErrorKind::PermissionDenied
            {
                return Err(gid_err);
            }
        } else {
            return Err(err);
        }
    }
    let mode = orig_meta.mode() & 0o7777;
    file.set_permissions(fs::Permissions::from_mode(mode))
}

/// The commit point: one `rename(2)` of `tmp` over `target`.
///
/// # Errors
/// The classified rename failure; `target` is untouched.
pub(super) fn replace_file(tmp: &Path, target: &Path) -> Result<(), AtomicWriteError> {
    fs::rename(tmp, target).map_err(|err| classify_io_error(target, WriteStage::Rename, err))
}

/// `fsync` the directory so the rename itself survives a power cut.
///
/// # Errors
/// [`AtomicWriteError::PostRenameSync`]: the rename already happened.
pub(super) fn sync_parent_dir(parent: &Path, target: &Path) -> Result<(), AtomicWriteError> {
    File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(|err| AtomicWriteError::PostRenameSync {
            path: target.to_path_buf(),
            parent: parent.to_path_buf(),
            message: err.to_string(),
        })
}
