//! Durable, Syncthing-safe file replacement.
//!
//! Every mutating verb renders its new bytes in memory (see `crate::ledger`)
//! and lands them through [`write_atomic_with_options`]. The module is
//! byte-opaque: it never parses, normalises or validates what it writes, and
//! never opens the existing target for writing. The only commit point is one
//! `rename(2)` / `MoveFileExW` of a fully synced sibling temp file.
//!
//! The pipeline, in order:
//! 1. validate the path (no filesystem mutation);
//! 2. create `~syncthing~medha-<pid>-<rand>.tmp` beside the target, `O_EXCL`,
//!    under an RAII guard that unlinks it on every early exit;
//! 3. write, flush and `fsync` the temp file;
//! 4. carry the target's mode and owner over (Unix), close the handle;
//! 5. optionally re-check that the target is still what the caller read;
//! 6. rename over the target;
//! 7. `fsync` the parent directory (Unix);
//! 8. best-effort sweep of orphaned temp files.

use std::fs::{self, File, Metadata, OpenOptions};
use std::hash::BuildHasher;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

mod error;
#[cfg(any(test, feature = "test-failpoints"))]
pub mod failpoint;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
use windows as platform;

pub use error::{AtomicWriteError, WriteStage, classify_io_error};

/// Consult the failpoint hook at one site; `Ok(())` when none is installed.
///
/// Without `cfg(test)` or `test-failpoints` this expands to `Ok(())` and the
/// arguments vanish: a release build carries no hook code at all.
#[cfg(any(test, feature = "test-failpoints"))]
macro_rules! failpoint {
    ($site:ident { $($field:ident $(: $value:expr)?),* $(,)? }) => {
        failpoint::trigger(failpoint::FailpointSite::$site { $($field $(: $value)?),* })
    };
}
#[cfg(not(any(test, feature = "test-failpoints")))]
macro_rules! failpoint {
    (@touch $field:ident : $value:expr) => {
        let _ = &$value;
    };
    (@touch $field:ident) => {
        let _ = &$field;
    };
    ($site:ident { $($field:ident $(: $value:expr)?),* $(,)? }) => {{
        // Keep the arguments "used" so a release build has no dead-code lints.
        $( failpoint!(@touch $field $(: $value)?); )*
        Ok::<(), AtomicWriteError>(())
    }};
}

/// Name prefix of the temp files; Syncthing ignores `~syncthing~*.tmp` everywhere.
pub const TEMP_PREFIX: &str = "~syncthing~medha-";
/// Name suffix of the temp files.
pub const TEMP_SUFFIX: &str = ".tmp";
/// Temp files older than this are treated as orphans of a crashed run.
pub const DEFAULT_STALE_TEMP_AGE: Duration = Duration::from_secs(300);

const MAX_TEMP_ATTEMPTS: usize = 16;
/// Total tries of the Windows rename: one plus nine retries.
const SHARING_ATTEMPTS: u32 = 10;
/// Pauses between those tries (550 ms in all).
const SHARING_BACKOFF_MS: [u64; 9] = [10, 20, 40, 80, 80, 80, 80, 80, 80];
/// `ERROR_SHARING_VIOLATION`.
const WIN_SHARING_VIOLATION: i32 = 32;
/// `ERROR_ACCESS_DENIED`, which Windows also raises for a briefly held file.
const WIN_ACCESS_DENIED: i32 = 5;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Pre-rename expectation on the target, to catch an external replacement
/// (Syncthing or Obsidian committing over the file between read and write).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExpectedTarget<'a> {
    /// Skip the check (`--force`, or a caller with no prior snapshot).
    #[default]
    Any,
    /// Refuse the rename if a file exists at the path right before it.
    MustNotExist,
    /// Refuse the rename if the path is missing or its bytes differ from these.
    ExactBytes(&'a [u8]),
}

/// Options for [`write_atomic_with_options`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteOptions<'a> {
    /// Pre-rename external-change guard.
    pub expected: ExpectedTarget<'a>,
    /// After the rename, delete orphaned temp files in the same directory at
    /// least this old. `None` disables the sweep; `Some(Duration::ZERO)`
    /// removes every temp file, including another live writer's.
    pub sweep_stale_age: Option<Duration>,
}

impl Default for WriteOptions<'_> {
    fn default() -> Self {
        Self {
            expected: ExpectedTarget::Any,
            sweep_stale_age: Some(DEFAULT_STALE_TEMP_AGE),
        }
    }
}

impl<'a> WriteOptions<'a> {
    /// For read-modify-write callers holding the exact bytes they read.
    #[must_use]
    pub fn expect_bytes(before: &'a [u8]) -> Self {
        Self {
            expected: ExpectedTarget::ExactBytes(before),
            sweep_stale_age: Some(DEFAULT_STALE_TEMP_AGE),
        }
    }

    /// For create-only writes.
    #[must_use]
    pub fn must_not_exist() -> Self {
        Self {
            expected: ExpectedTarget::MustNotExist,
            sweep_stale_age: Some(DEFAULT_STALE_TEMP_AGE),
        }
    }
}

/// What a committed write did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteReport {
    pub bytes_written: usize,
    pub target_existed: bool,
    pub swept_temps: usize,
}

/// Owns the temp file's handle and unlinks the file on every exit until the
/// rename has succeeded. The handle is closed first: Windows refuses to delete
/// a file that is still open.
struct TempGuard {
    path: PathBuf,
    file: Option<File>,
    armed: bool,
}

impl TempGuard {
    fn new(path: PathBuf, file: File) -> Self {
        Self {
            path,
            file: Some(file),
            armed: true,
        }
    }

    fn disarm(&mut self) {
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

/// Land `bytes` durably and atomically at `path` with [`WriteOptions::default`].
///
/// # Errors
/// See [`write_atomic_with_options`].
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<WriteReport, AtomicWriteError> {
    write_atomic_with_options(path, bytes, &WriteOptions::default())
}

/// Land `bytes` durably and atomically at `path`.
///
/// Readers see either the complete old bytes or the complete new bytes. On any
/// error but [`AtomicWriteError::PostRenameSync`] the target is as it was.
///
/// # Errors
/// An [`AtomicWriteError`]; its `exit_code` and `MedhaError` conversion carry
/// the exit-code mapping.
pub fn write_atomic_with_options(
    path: &Path,
    bytes: &[u8],
    options: &WriteOptions<'_>,
) -> Result<WriteReport, AtomicWriteError> {
    // Step 1: validate, mutating nothing.
    let (parent, target_existed, orig_meta) = validate_target(path)?;

    // Step 2: a sibling temp file, unlinked by the guard on any early exit.
    let (file, tmp_path) = create_temp(path, parent)?;
    let mut guard = TempGuard::new(tmp_path.clone(), file);

    if let Some(file) = guard.file.as_mut() {
        // Step 3: full buffer, flushed and fsynced.
        write_payload(file, &tmp_path, path, bytes)?;

        // Step 4: mode and owner.
        #[cfg(unix)]
        if let Some(meta) = orig_meta.as_ref() {
            platform::preserve_mode_and_ownership(file, meta)
                .map_err(|err| classify_io_error(path, WriteStage::PreserveMetadata, err))?;
        }
    }
    #[cfg(not(unix))]
    let _ = &orig_meta;
    guard.file = None;

    // Step 5: has someone else replaced the target since the caller read it?
    failpoint!(BeforeExpectedCheck {
        tmp_path: &tmp_path,
        target: path
    })?;
    check_expected(path, options.expected)?;

    // Step 6: the commit point.
    failpoint!(BeforeRename {
        tmp_path: &tmp_path,
        target: path
    })?;
    let create_only = options.expected == ExpectedTarget::MustNotExist;
    platform::replace_file(&tmp_path, path, create_only)?;
    guard.disarm();

    // Step 7: the new bytes are live; make the directory entry durable.
    failpoint!(BeforeDirSync {
        target: path,
        parent
    })?;
    platform::sync_parent_dir(parent, path)?;

    // Step 8: cleanup never fails a write that already committed.
    let swept_temps = options
        .sweep_stale_age
        .map_or(0, |max_age| sweep_stale_temps(parent, max_age));

    Ok(WriteReport {
        bytes_written: bytes.len(),
        target_existed,
        swept_temps,
    })
}

/// Best-effort removal of orphaned `~syncthing~medha-*.tmp` regular files in
/// `dir` whose modification time is at least `max_age` old. Returns how many
/// were removed; never fails.
#[must_use]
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
        // `DirEntry::file_type` does not follow symlinks.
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
        // `attempt - 1` indexes the pause that follows this failed attempt.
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

/// Step 1. Returns the parent directory, whether the target exists, and its
/// metadata (followed through symlinks, `None` when unavailable).
fn validate_target(path: &Path) -> Result<(&Path, bool, Option<Metadata>), AtomicWriteError> {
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

/// 8 lowercase hex digits drawn from the OS-seeded `RandomState`.
fn random_hex() -> String {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    // Truncation to 32 bits is the point: the name needs 8 hex digits.
    #[allow(clippy::cast_possible_truncation)]
    let r = std::collections::hash_map::RandomState::new().hash_one(n) as u32;
    format!("{r:08x}")
}

/// Step 2. Create the temp file exclusively inside `parent`.
fn create_temp(path: &Path, parent: &Path) -> Result<(File, PathBuf), AtomicWriteError> {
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
fn write_payload(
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

/// A create-only write found a file at `path`.
fn target_created(path: &Path) -> AtomicWriteError {
    AtomicWriteError::TargetModified {
        path: path.to_path_buf(),
        detail: "target file was created before rename".to_owned(),
    }
}

/// Step 5.
fn check_expected(path: &Path, expected: ExpectedTarget<'_>) -> Result<(), AtomicWriteError> {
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

#[cfg(test)]
mod tests {
    use super::failpoint::{self, FailpointAction, FailpointSite};
    use super::*;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(label: &str) -> io::Result<Self> {
            let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("medha-atomic-{}-{n}-{label}", std::process::id()));
            fs::create_dir_all(&dir)?;
            Ok(Self(dir))
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entries(dir: &Path) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(dir)? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        Ok(names)
    }

    #[test]
    fn an_error_after_the_payload_write_leaves_no_temp_file() -> io::Result<()> {
        let dir = TestDir::new("guard")?;
        let target = dir.0.join("project.md");
        fs::write(&target, b"original")?;
        let _hook = failpoint::install(|site| match site {
            FailpointSite::BeforeExpectedCheck { .. } => {
                FailpointAction::FailIo(io::Error::other("injected"))
            }
            _ => FailpointAction::Continue,
        });

        assert!(write_atomic(&target, b"replacement").is_err());

        assert_eq!(fs::read(&target)?, b"original");
        assert_eq!(entries(&dir.0)?, ["project.md"]);
        Ok(())
    }

    #[test]
    fn a_create_only_write_does_not_overwrite_a_file_that_landed_in_between() -> io::Result<()> {
        let dir = TestDir::new("create-only-race")?;
        let target = dir.0.join("note.md");
        let landed = target.clone();
        let _hook = failpoint::install(move |site| {
            if matches!(site, FailpointSite::BeforeRename { .. }) {
                let _ = fs::write(&landed, b"external");
            }
            FailpointAction::Continue
        });

        let err = write_atomic_with_options(&target, b"mine", &WriteOptions::must_not_exist())
            .err()
            .ok_or_else(|| io::Error::other("the write overwrote the external file"))?;

        assert!(
            matches!(err, AtomicWriteError::TargetModified { .. }),
            "{err:?}"
        );
        assert_eq!(fs::read(&target)?, b"external");
        assert_eq!(entries(&dir.0)?, ["note.md"]);
        Ok(())
    }

    #[test]
    fn a_create_only_write_lands_and_an_overwrite_still_replaces() -> io::Result<()> {
        let dir = TestDir::new("create-only")?;
        let target = dir.0.join("note.md");

        write_atomic_with_options(&target, b"first", &WriteOptions::must_not_exist())
            .map_err(io::Error::other)?;
        assert_eq!(fs::read(&target)?, b"first");
        assert_eq!(entries(&dir.0)?, ["note.md"]);

        write_atomic(&target, b"second").map_err(io::Error::other)?;
        assert_eq!(fs::read(&target)?, b"second");
        assert_eq!(entries(&dir.0)?, ["note.md"]);
        Ok(())
    }
}
