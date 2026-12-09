//! Windows helpers: `MoveFileExW` with a bounded retry on sharing violations.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use super::error::AtomicWriteError;
use super::retry_on_sharing_violation;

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
fn move_file_ex(tmp: &Path, target: &Path) -> io::Result<()> {
    let from = to_wide(tmp);
    let to = to_wide(target);
    // SAFETY: both buffers are NUL-terminated UTF-16 that outlive the call.
    let ok = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// The commit point, retried while Obsidian, Defender or Syncthing hold `target`.
///
/// # Errors
/// The classified rename failure, or `SharingViolation` after 10 attempts.
pub(super) fn replace_file(tmp: &Path, target: &Path) -> Result<(), AtomicWriteError> {
    retry_on_sharing_violation(target, || move_file_ex(tmp, target), std::thread::sleep)
}

/// Windows cannot flush a directory handle without privileges;
/// `MOVEFILE_WRITE_THROUGH` already asked for the metadata to reach disk.
///
/// # Errors
/// Never.
pub(super) fn sync_parent_dir(_parent: &Path, _target: &Path) -> Result<(), AtomicWriteError> {
    Ok(())
}
