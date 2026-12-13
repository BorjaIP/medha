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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExpectedTarget<'a> {
    #[default]
    Any,
    MustNotExist,
    ExactBytes(&'a [u8]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteOptions<'a> {
    pub expected: ExpectedTarget<'a>,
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
    #[must_use]
    pub fn expect_bytes(before: &'a [u8]) -> Self {
        Self {
            expected: ExpectedTarget::ExactBytes(before),
            sweep_stale_age: Some(DEFAULT_STALE_TEMP_AGE),
        }
    }

    #[must_use]
    pub fn must_not_exist() -> Self {
        Self {
            expected: ExpectedTarget::MustNotExist,
            sweep_stale_age: Some(DEFAULT_STALE_TEMP_AGE),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteReport {
    pub bytes_written: usize,
    pub target_existed: bool,
    pub swept_temps: usize,
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<WriteReport, AtomicWriteError> {
    write_atomic_with_options(path, bytes, &WriteOptions::default())
}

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
