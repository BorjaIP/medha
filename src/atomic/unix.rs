//! Unix helpers: mode and ownership carry-over, `rename(2)`, directory `fsync`.

use std::fs::{self, File, Metadata};
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
use std::path::Path;

use super::error::{AtomicWriteError, WriteStage, classify_io_error};
use super::target_created;

/// `EINVAL` or `EOPNOTSUPP`: the filesystem (FAT32, exFAT, CIFS, FUSE) has no
/// such operation, so there is nothing to carry over.
fn unsupported(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
    )
}

/// Whether the temp file's owner differs from the one it must take.
fn owner_differs(current: &Metadata, uid: u32, gid: u32) -> bool {
    (current.uid(), current.gid()) != (uid, gid)
}

/// Give the open temp file the mode and owner of the file it will replace.
///
/// Works on the descriptor, not the path, so nothing can swap the file
/// between the check and the change. `fchown` runs before `fchmod` because a
/// later `fchown` would clear `S_ISUID` / `S_ISGID`.
///
/// # Errors
/// Any `fchown` / `fchmod` failure other than a non-root caller being unable
/// to hand the file to another user or group, or a filesystem without
/// ownership or modes, which are best-effort.
pub(super) fn preserve_mode_and_ownership(file: &File, orig_meta: &Metadata) -> io::Result<()> {
    let uid = orig_meta.uid();
    let gid = orig_meta.gid();
    if owner_differs(&file.metadata()?, uid, gid)
        && let Err(err) = fchown(file, Some(uid), Some(gid))
    {
        if err.kind() == io::ErrorKind::PermissionDenied {
            // A non-root caller cannot change the uid to another user; keep
            // the group if allowed and treat EPERM there as best-effort.
            if let Err(gid_err) = fchown(file, None, Some(gid))
                && gid_err.kind() != io::ErrorKind::PermissionDenied
                && !unsupported(&gid_err)
            {
                return Err(gid_err);
            }
        } else if !unsupported(&err) {
            return Err(err);
        }
    }
    let mode = orig_meta.mode() & 0o7777;
    match file.set_permissions(fs::Permissions::from_mode(mode)) {
        Err(err) if !unsupported(&err) => Err(err),
        _ => Ok(()),
    }
}

/// The commit point: one `rename(2)` of `tmp` over `target`.
///
/// A create-only write links instead, which fails if anything landed at
/// `target` after the caller's check; `rename` would silently replace it.
///
/// # Errors
/// [`AtomicWriteError::TargetModified`] when a create-only write finds `target`
/// taken, else the classified rename failure; `target` is untouched.
pub(super) fn replace_file(
    tmp: &Path,
    target: &Path,
    create_only: bool,
) -> Result<(), AtomicWriteError> {
    if create_only {
        match fs::hard_link(tmp, target) {
            Ok(()) => {
                let _ = fs::remove_file(tmp);
                return Ok(());
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                return Err(target_created(target));
            }
            // FAT32, exFAT and some shares have no hard links; rename still works there.
            Err(_) => {}
        }
    }
    fs::rename(tmp, target).map_err(|err| classify_io_error(target, WriteStage::Rename, err))
}

/// `EBADF` is 9 on every Unix; std has no kind for it.
const EBADF: i32 = 9;

/// True when the filesystem refuses `fsync` on a directory (`EINVAL`,
/// `EOPNOTSUPP`, `ENOSYS`, `EBADF`: CIFS/SMB, FAT32, exFAT, FUSE, some NFS).
fn dir_fsync_unsupported(err: &io::Error) -> bool {
    unsupported(err) || err.raw_os_error() == Some(EBADF)
}

/// `fsync` the directory so the rename itself survives a power cut.
///
/// A filesystem that cannot sync a directory has nothing to flush, so that is
/// not a failure.
///
/// # Errors
/// [`AtomicWriteError::PostRenameSync`]: the rename already happened.
pub(super) fn sync_parent_dir(parent: &Path, target: &Path) -> Result<(), AtomicWriteError> {
    match File::open(parent).and_then(|dir| dir.sync_all()) {
        Err(err) if !dir_fsync_unsupported(&err) => Err(AtomicWriteError::PostRenameSync {
            path: target.to_path_buf(),
            parent: parent.to_path_buf(),
            message: err.to_string(),
        }),
        _ => Ok(()),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn dir_fsync_refusals_are_not_failures() {
        for code in [errno::EINVAL, errno::EOPNOTSUPP, errno::ENOSYS, EBADF] {
            assert!(
                dir_fsync_unsupported(&io::Error::from_raw_os_error(code)),
                "errno {code}"
            );
        }
        assert!(dir_fsync_unsupported(&io::ErrorKind::Unsupported.into()));
    }

    #[test]
    fn unsupported_owner_and_mode_errors_are_ignored() {
        for code in [errno::EINVAL, errno::EOPNOTSUPP] {
            assert!(
                unsupported(&io::Error::from_raw_os_error(code)),
                "errno {code}"
            );
        }
        for code in [errno::EIO, errno::ENOSPC] {
            assert!(
                !unsupported(&io::Error::from_raw_os_error(code)),
                "errno {code}"
            );
        }
    }

    #[test]
    fn matching_ownership_skips_fchown() -> io::Result<()> {
        let meta = fs::metadata(std::env::temp_dir())?;
        assert!(!owner_differs(&meta, meta.uid(), meta.gid()));
        assert!(owner_differs(&meta, meta.uid().wrapping_add(1), meta.gid()));
        assert!(owner_differs(&meta, meta.uid(), meta.gid().wrapping_add(1)));
        Ok(())
    }

    #[test]
    fn dir_fsync_real_io_errors_still_fail() {
        for code in [errno::EIO, errno::ENOSPC] {
            assert!(
                !dir_fsync_unsupported(&io::Error::from_raw_os_error(code)),
                "errno {code}"
            );
        }
    }

    mod errno {
        pub const EIO: i32 = 5;
        pub const ENOSPC: i32 = 28;
        pub const EINVAL: i32 = 22;
        pub const ENOSYS: i32 = 38;
        pub const EOPNOTSUPP: i32 = 95;
    }
}
