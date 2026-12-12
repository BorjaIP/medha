//! Fault injection and the deterministic kill-mid-write test.
//! Runs only with `--features test-failpoints`.

use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use medha::atomic::failpoint::{self, FailpointAction, FailpointSite};
use medha::atomic::{
    AtomicWriteError, TEMP_PREFIX, TEMP_SUFFIX, WriteOptions, WriteStage, write_atomic,
    write_atomic_with_options,
};
use medha::error::MedhaError;

mod kill_mid_write;
type TestResult = Result<(), Box<dyn Error>>;

static DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A fresh directory under the system temp dir, removed on drop.
struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(label: &str) -> Result<Self, Box<dyn Error>> {
        let n = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "medha-failpoint-{}-{n}-{label}",
            std::process::id()
        ));
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn temp_leftovers(dir: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX) {
            found.push(name);
        }
    }
    Ok(found)
}

#[test]
fn failpoint_mid_write_disk_full_cleans_temp_and_preserves_original() -> TestResult {
    let dir = TestDir::new("enospc")?;
    let target = dir.join("project.md");
    fs::write(&target, b"original-content")?;

    let _guard = failpoint::install(|site| match site {
        FailpointSite::MidWrite { .. } => FailpointAction::FailIo(io::Error::new(
            io::ErrorKind::StorageFull,
            "injected ENOSPC",
        )),
        _ => FailpointAction::Continue,
    });
    let err = write_atomic(&target, b"replacement-content-that-must-not-land")
        .err()
        .ok_or("write survived an injected ENOSPC")?;

    assert!(
        matches!(
            err,
            AtomicWriteError::DiskFull {
                stage: WriteStage::Write,
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(err.exit_code(), 1);
    assert!(!err.target_was_updated());
    assert_eq!(MedhaError::from(err).code(), 1);
    assert_eq!(fs::read(&target)?, b"original-content");
    assert!(temp_leftovers(&dir.path)?.is_empty());
    Ok(())
}

#[test]
fn failpoint_rename_cross_device_and_permission_denied_clean_temp() -> TestResult {
    let dir = TestDir::new("rename")?;
    let target = dir.join("project.md");
    fs::write(&target, b"original")?;

    {
        let _guard = failpoint::install(|site| match site {
            FailpointSite::BeforeRename { .. } => FailpointAction::FailIo(io::Error::new(
                io::ErrorKind::CrossesDevices,
                "injected EXDEV",
            )),
            _ => FailpointAction::Continue,
        });
        let err = write_atomic(&target, b"replacement")
            .err()
            .ok_or("write survived an injected EXDEV")?;
        assert!(
            matches!(err, AtomicWriteError::CrossDevice { .. }),
            "{err:?}"
        );
        assert_eq!(err.exit_code(), 1);
        assert_eq!(MedhaError::from(err).code(), 1);
        assert_eq!(fs::read(&target)?, b"original");
        assert!(temp_leftovers(&dir.path)?.is_empty());
    }

    {
        let _guard = failpoint::install(|site| match site {
            FailpointSite::BeforeRename { .. } => FailpointAction::FailIo(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "injected EACCES",
            )),
            _ => FailpointAction::Continue,
        });
        let err = write_atomic(&target, b"replacement")
            .err()
            .ok_or("write survived an injected EACCES")?;
        assert!(
            matches!(
                err,
                AtomicWriteError::PermissionDenied {
                    stage: WriteStage::Rename,
                    ..
                }
            ),
            "{err:?}"
        );
        assert_eq!(err.exit_code(), 1);
        assert_eq!(fs::read(&target)?, b"original");
        assert!(temp_leftovers(&dir.path)?.is_empty());
    }
    Ok(())
}

#[test]
fn failpoint_target_replaced_underneath_us_detected_pre_rename() -> TestResult {
    let dir = TestDir::new("occ")?;
    let target = dir.join("project.md");
    fs::write(&target, b"version-1")?;

    {
        let _guard = failpoint::install(|site| match site {
            FailpointSite::BeforeExpectedCheck { target, .. } => {
                match fs::write(target, b"syncthing-version-2") {
                    Ok(()) => FailpointAction::Continue,
                    Err(err) => FailpointAction::FailIo(err),
                }
            }
            _ => FailpointAction::Continue,
        });
        let err = write_atomic_with_options(
            &target,
            b"local-version-2",
            &WriteOptions::expect_bytes(b"version-1"),
        )
        .err()
        .ok_or("a replaced target went unnoticed")?;
        assert!(
            matches!(err, AtomicWriteError::TargetModified { .. }),
            "{err:?}"
        );
        assert_eq!(err.exit_code(), 3);
        assert_eq!(MedhaError::from(err).code(), 3);
        assert_eq!(fs::read(&target)?, b"syncthing-version-2");
        assert!(temp_leftovers(&dir.path)?.is_empty());
    }

    let fresh = dir.join("fresh.md");
    {
        let _guard = failpoint::install(|site| match site {
            FailpointSite::BeforeExpectedCheck { target, .. } => {
                match fs::write(target, b"appeared") {
                    Ok(()) => FailpointAction::Continue,
                    Err(err) => FailpointAction::FailIo(err),
                }
            }
            _ => FailpointAction::Continue,
        });
        let err = write_atomic_with_options(&fresh, b"mine", &WriteOptions::must_not_exist())
            .err()
            .ok_or("a file created underneath us went unnoticed")?;
        assert!(
            matches!(err, AtomicWriteError::TargetModified { .. }),
            "{err:?}"
        );
        assert_eq!(err.exit_code(), 3);
        assert_eq!(fs::read(&fresh)?, b"appeared");
        assert!(temp_leftovers(&dir.path)?.is_empty());
    }
    Ok(())
}

#[test]
fn failpoint_post_rename_dir_sync_reports_target_updated() -> TestResult {
    let dir = TestDir::new("dirsync")?;
    let target = dir.join("project.md");
    fs::write(&target, b"before-sync-fail")?;

    let _guard = failpoint::install(|site| match site {
        FailpointSite::BeforeDirSync { .. } => {
            FailpointAction::FailIo(io::Error::other("injected dir fsync EIO"))
        }
        _ => FailpointAction::Continue,
    });
    let err = write_atomic(&target, b"after-rename-committed")
        .err()
        .ok_or("write survived an injected directory fsync failure")?;

    assert!(
        matches!(err, AtomicWriteError::PostRenameSync { .. }),
        "{err:?}"
    );
    assert_eq!(err.exit_code(), 1);
    assert!(err.target_was_updated());
    assert!(err.to_string().contains("was replaced"), "{err}");
    assert_eq!(fs::read(&target)?, b"after-rename-committed");
    Ok(())
}
