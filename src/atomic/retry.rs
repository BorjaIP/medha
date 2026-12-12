//! Bounded retry around the Windows rename while the target is briefly held.

use std::io;
use std::path::Path;
use std::time::Duration;

use super::error::{AtomicWriteError, WriteStage, classify_io_error};

/// Total tries of the Windows rename: one plus nine retries.
const SHARING_ATTEMPTS: u32 = 10;
/// Pauses between those tries (550 ms in all).
const SHARING_BACKOFF_MS: [u64; 9] = [10, 20, 40, 80, 80, 80, 80, 80, 80];
/// `ERROR_SHARING_VIOLATION`.
const WIN_SHARING_VIOLATION: i32 = 32;
/// `ERROR_ACCESS_DENIED`, which Windows also raises for a briefly held file.
const WIN_ACCESS_DENIED: i32 = 5;

/// Run `op` (the Windows rename) up to ten times, pausing 10, 20, 40, then
/// 80 ms between tries, while it fails with a sharing violation or access
/// denied. Any other error returns at once, classified, without sleeping.
///
/// Platform-independent so the schedule is testable everywhere; `sleep_fn`
/// is injected for the same reason.
///
/// # Errors
/// [`AtomicWriteError::SharingViolation`] once the attempts run out, or the
/// classified error of a non-retryable failure.
pub fn retry_on_sharing_violation<Op, Sleep>(
    path: &Path,
    mut op: Op,
    mut sleep_fn: Sleep,
) -> Result<(), AtomicWriteError>
where
    Op: FnMut() -> Result<(), io::Error>,
    Sleep: FnMut(Duration),
{
    let mut attempt: u32 = 0;
    loop {
        attempt += 1;
        let err = match op() {
            Ok(()) => return Ok(()),
            Err(err) => err,
        };
        let retryable = matches!(
            err.raw_os_error(),
            Some(WIN_SHARING_VIOLATION | WIN_ACCESS_DENIED)
        );
        if !retryable {
            return Err(classify_io_error(path, WriteStage::Rename, err));
        }
        let pause = usize::try_from(attempt - 1)
            .ok()
            .and_then(|index| SHARING_BACKOFF_MS.get(index));
        match pause {
            Some(&ms) if attempt < SHARING_ATTEMPTS => sleep_fn(Duration::from_millis(ms)),
            _ => {
                return Err(AtomicWriteError::SharingViolation {
                    path: path.to_path_buf(),
                    attempts: attempt,
                    message: err.to_string(),
                });
            }
        }
    }
}
