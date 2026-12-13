use std::io;
use std::path::Path;
use std::time::Duration;

use super::error::{AtomicWriteError, WriteStage, classify_io_error};

const SHARING_ATTEMPTS: u32 = 10;
const SHARING_BACKOFF_MS: [u64; 9] = [10, 20, 40, 80, 80, 80, 80, 80, 80];
const WIN_SHARING_VIOLATION: i32 = 32;
const WIN_ACCESS_DENIED: i32 = 5;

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
