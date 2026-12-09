//! Windows helpers: `MoveFileExW` with a bounded retry on sharing violations.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use super::error::AtomicWriteError;
use super::{retry_on_sharing_violation, target_created};

const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn MoveFileExW(
        lp_existing_file_name: *const u16,
        lp_new_file_name: *const u16,
        dw_flags: u32,
    ) -> i32;
}

fn to_wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// One `MoveFileExW`. `MOVEFILE_COPY_ALLOWED` is left out on purpose: a
/// cross-volume move must fail with `ERROR_NOT_SAME_DEVICE`, not degrade into
/// a non-atomic copy and delete.
///
/// A create-only move omits `MOVEFILE_REPLACE_EXISTING`, so it fails with
/// `AlreadyExists` instead of replacing a file that landed after the check.
fn move_file_ex(tmp: &Path, target: &Path, create_only: bool) -> io::Result<()> {
    let from = to_wide(tmp);
    let to = to_wide(target);
    let flags = if create_only {
        MOVEFILE_WRITE_THROUGH
    } else {
        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH
    };
    // SAFETY: both buffers are NUL-terminated UTF-16 that outlive the call.
    let ok = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// The commit point, retried while Obsidian, Defender or Syncthing hold `target`.
///
/// # Errors
/// `TargetModified` when a create-only write finds `target` taken, else the
/// classified rename failure, or `SharingViolation` after 10 attempts.
pub(super) fn replace_file(
    tmp: &Path,
    target: &Path,
    create_only: bool,
) -> Result<(), AtomicWriteError> {
    let mut taken = false;
    let result = retry_on_sharing_violation(
        target,
        || {
            move_file_ex(tmp, target, create_only)
                .inspect_err(|err| taken = err.kind() == io::ErrorKind::AlreadyExists)
        },
        std::thread::sleep,
    );
    if create_only && taken {
        return Err(target_created(target));
    }
    result
}

/// Windows cannot flush a directory handle without privileges;
/// `MOVEFILE_WRITE_THROUGH` already asked for the metadata to reach disk.
///
/// # Errors
/// Never.
pub(super) fn sync_parent_dir(_parent: &Path, _target: &Path) -> Result<(), AtomicWriteError> {
    Ok(())
}
