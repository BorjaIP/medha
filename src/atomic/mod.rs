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
        $( failpoint!(@touch $field $(: $value)?); )*
        Ok::<(), AtomicWriteError>(())
    }};
}

mod error;
#[cfg(any(test, feature = "test-failpoints"))]
pub mod failpoint;
mod retry;
mod temp;
#[cfg(unix)]
mod unix;
mod validate;
#[cfg(windows)]
mod windows;
mod write;

pub use error::{AtomicWriteError, WriteStage, classify_io_error};
pub use retry::retry_on_sharing_violation;
pub use temp::{DEFAULT_STALE_TEMP_AGE, TEMP_PREFIX, TEMP_SUFFIX, sweep_stale_temps};
pub use write::{
    ExpectedTarget, WriteOptions, WriteReport, write_atomic, write_atomic_with_options,
};

#[cfg(test)]
mod tests {
    use super::failpoint::{self, FailpointAction, FailpointSite};
    use super::temp::TEMP_COUNTER;
    use super::*;
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::Ordering;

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
