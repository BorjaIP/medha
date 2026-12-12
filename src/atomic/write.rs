//! The write pipeline: options, the report, and the ordered steps that land a
//! buffer atomically.

use std::path::Path;
use std::time::Duration;

#[cfg(unix)]
use super::unix as platform;
#[cfg(windows)]
use super::windows as platform;

use super::error::{AtomicWriteError, WriteStage, classify_io_error};
#[cfg(any(test, feature = "test-failpoints"))]
use super::failpoint;
use super::temp::{
    DEFAULT_STALE_TEMP_AGE, TempGuard, create_temp, sweep_stale_temps, write_payload,
};
use super::validate::{check_expected, validate_target};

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
    let (parent, target_existed, orig_meta) = validate_target(path)?;

    let (file, tmp_path) = create_temp(path, parent)?;
    let mut guard = TempGuard::new(tmp_path.clone(), file);

    if let Some(file) = guard.file.as_mut() {
        write_payload(file, &tmp_path, path, bytes)?;

        #[cfg(unix)]
        if let Some(meta) = orig_meta.as_ref() {
            platform::preserve_mode_and_ownership(file, meta)
                .map_err(|err| classify_io_error(path, WriteStage::PreserveMetadata, err))?;
        }
    }
    #[cfg(not(unix))]
    let _ = &orig_meta;
    guard.file = None;

    failpoint!(BeforeExpectedCheck {
        tmp_path: &tmp_path,
        target: path
    })?;
    check_expected(path, options.expected)?;

    failpoint!(BeforeRename {
        tmp_path: &tmp_path,
        target: path
    })?;
    let create_only = options.expected == ExpectedTarget::MustNotExist;
    platform::replace_file(&tmp_path, path, create_only)?;
    guard.disarm();

    failpoint!(BeforeDirSync {
        target: path,
        parent
    })?;
    platform::sync_parent_dir(parent, path)?;

    let swept_temps = options
        .sweep_stale_age
        .map_or(0, |max_age| sweep_stale_temps(parent, max_age));

    Ok(WriteReport {
        bytes_written: bytes.len(),
        target_existed,
        swept_temps,
    })
}
