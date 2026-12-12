//! Temp-file lifecycle: the sibling temp name, its guarded creation, the
//! payload write and the orphan sweep.

use std::fs::{self, File, OpenOptions};
use std::hash::BuildHasher;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use super::error::{AtomicWriteError, WriteStage, classify_io_error};
#[cfg(any(test, feature = "test-failpoints"))]
use super::failpoint;

/// Name prefix of the temp files; Syncthing ignores `~syncthing~*.tmp` everywhere.
pub const TEMP_PREFIX: &str = "~syncthing~medha-";
/// Name suffix of the temp files.
pub const TEMP_SUFFIX: &str = ".tmp";
/// Temp files older than this are treated as orphans of a crashed run.
pub const DEFAULT_STALE_TEMP_AGE: Duration = Duration::from_secs(300);

const MAX_TEMP_ATTEMPTS: usize = 16;

pub(super) static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Owns the temp file's handle and unlinks the file on every exit until the
/// rename has succeeded. The handle is closed first: Windows refuses to delete
/// a file that is still open.
pub(super) struct TempGuard {
    path: PathBuf,
    pub(super) file: Option<File>,
    armed: bool,
}

impl TempGuard {
    pub(super) fn new(path: PathBuf, file: File) -> Self {
        Self {
            path,
            file: Some(file),
            armed: true,
        }
    }

    pub(super) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempGuard {
    fn drop(&mut self) {
        self.file.take();
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Step 2. Create the temp file exclusively inside `parent`.
pub(super) fn create_temp(path: &Path, parent: &Path) -> Result<(File, PathBuf), AtomicWriteError> {
    let pid = std::process::id();
    let mut last: Option<io::Error> = None;
    for _ in 0..MAX_TEMP_ATTEMPTS {
        let name = format!("{TEMP_PREFIX}{pid}-{}{TEMP_SUFFIX}", random_hex());
        let tmp_path = parent.join(name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
        {
            Ok(file) => return Ok((file, tmp_path)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => last = Some(err),
            Err(err) => return Err(classify_io_error(path, WriteStage::CreateTemp, err)),
        }
    }
    let err = last.unwrap_or_else(|| io::Error::other("temp name attempts exhausted"));
    Err(classify_io_error(path, WriteStage::CreateTemp, err))
}

/// 8 lowercase hex digits drawn from the OS-seeded `RandomState`.
fn random_hex() -> String {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    #[allow(clippy::cast_possible_truncation)]
    let r = std::collections::hash_map::RandomState::new().hash_one(n) as u32;
    format!("{r:08x}")
}

/// Where to cut the buffer so a failpoint can observe a half-written temp
/// file; only with a hook installed, never in a release build.
#[cfg(any(test, feature = "test-failpoints"))]
fn mid_write_split(bytes: &[u8]) -> Option<usize> {
    (failpoint::is_installed() && bytes.len() >= 2).then_some(bytes.len() / 2)
}

#[cfg(not(any(test, feature = "test-failpoints")))]
#[inline(always)]
fn mid_write_split(_bytes: &[u8]) -> Option<usize> {
    None
}

/// Step 3.
pub(super) fn write_payload(
    file: &mut File,
    tmp_path: &Path,
    path: &Path,
    bytes: &[u8],
) -> Result<(), AtomicWriteError> {
    let at = |stage: WriteStage| move |err: io::Error| classify_io_error(path, stage, err);
    failpoint!(BeforeWrite {
        tmp_path,
        target: path
    })?;
    match mid_write_split(bytes) {
        Some(mid) => {
            let (head, tail) = bytes.split_at(mid);
            file.write_all(head).map_err(at(WriteStage::Write))?;
            file.flush().map_err(at(WriteStage::Flush))?;
            failpoint!(MidWrite {
                tmp_path,
                target: path,
                bytes_written: head.len()
            })?;
            file.write_all(tail).map_err(at(WriteStage::Write))?;
        }
        None => file.write_all(bytes).map_err(at(WriteStage::Write))?,
    }
    file.flush().map_err(at(WriteStage::Flush))?;
    file.sync_all().map_err(at(WriteStage::SyncFile))
}

pub fn sweep_stale_temps(dir: &Path, max_age: Duration) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !(name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX)) {
            continue;
        }
        if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
            continue;
        }
        let stale = max_age.is_zero()
            || entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|mtime| now.duration_since(mtime).is_ok_and(|age| age >= max_age));
        if stale && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}
