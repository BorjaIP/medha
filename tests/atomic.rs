//! The atomic writer: byte-exact persistence, metadata preservation, error
//! mapping and lock-free reader safety.

use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use medha::atomic::{
    AtomicWriteError, TEMP_PREFIX, TEMP_SUFFIX, WriteOptions, WriteReport,
    retry_on_sharing_violation, write_atomic, write_atomic_with_options,
};
use medha::error::MedhaError;
use medha::ledger::Document;

type TestResult = Result<(), Box<dyn Error>>;

static DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A fresh directory under the system temp dir, removed on drop.
struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(label: &str) -> Result<Self, Box<dyn Error>> {
        let n = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("medha-atomic-{}-{n}-{label}", std::process::id()));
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

fn fixture(name: &str) -> PathBuf {
    [
        env!("CARGO_MANIFEST_DIR"),
        "tests/fixtures/byte-stability",
        name,
    ]
    .iter()
    .collect()
}

#[test]
fn write_new_and_overwrite_existing_byte_exact() -> TestResult {
    let dir = TestDir::new("byte-exact")?;
    let target = dir.join("project.md");

    let report = write_atomic(&target, b"hello\r\n")?;
    assert_eq!(
        report,
        WriteReport {
            bytes_written: 7,
            target_existed: false,
            swept_temps: 0
        }
    );
    assert_eq!(fs::read(&target)?, b"hello\r\n");
    assert!(temp_leftovers(&dir.path)?.is_empty());

    let report = write_atomic(&target, b"\xEF\xBB\xBFworld")?;
    assert!(report.target_existed);
    assert_eq!(report.bytes_written, 8);
    assert_eq!(fs::read(&target)?, b"\xEF\xBB\xBFworld");
    assert!(temp_leftovers(&dir.path)?.is_empty());
    Ok(())
}

#[test]
fn codec_roundtrip_write_preserves_crlf_bom_and_no_trailing_newline() -> TestResult {
    let dir = TestDir::new("codec")?;
    for name in ["crlf-project.md", "bom-project.md"] {
        let path = dir.join(name);
        fs::copy(fixture(name), &path)?;

        let before = fs::read(&path)?;
        let mut doc = Document::from_bytes(&before)?;
        assert!(doc.set_status("keep-my-bytes", "in-progress")?);
        write_atomic_with_options(
            &path,
            doc.render_bytes(),
            &WriteOptions::expect_bytes(&before),
        )?;

        let after = fs::read(&path)?;
        assert_eq!(after, doc.render_bytes(), "{name}");
        assert_ne!(after, before, "{name}: the status change must land");
        if name == "crlf-project.md" {
            assert!(
                after
                    .iter()
                    .enumerate()
                    .all(|(i, &b)| b != b'\n' || (i > 0 && after[i - 1] == b'\r')),
                "bare LF written into a CRLF ledger"
            );
        } else {
            assert!(after.starts_with(b"\xEF\xBB\xBF"));
            assert!(!after.ends_with(b"\n"));
        }
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn unix_preserves_file_mode_and_ownership() -> TestResult {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let dir = TestDir::new("mode")?;
    let target = dir.join("project.md");
    fs::write(&target, b"seed")?;
    fs::set_permissions(&target, fs::Permissions::from_mode(0o664))?;
    let before = fs::metadata(&target)?;
    let owner = (before.uid(), before.gid());

    write_atomic(&target, b"updated-1")?;
    let after = fs::metadata(&target)?;
    assert_eq!(after.mode() & 0o7777, 0o664);
    assert_eq!((after.uid(), after.gid()), owner);
    assert_eq!(fs::read(&target)?, b"updated-1");

    fs::set_permissions(&target, fs::Permissions::from_mode(0o640))?;
    write_atomic(&target, b"updated-2")?;
    assert_eq!(fs::metadata(&target)?.mode() & 0o7777, 0o640);
    Ok(())
}

#[cfg(unix)]
#[test]
fn permission_denied_on_readonly_dir_leaves_original_intact() -> TestResult {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let dir = TestDir::new("readonly")?;
    if fs::metadata(&dir.path)?.uid() == 0 {
        // Root ignores directory modes, so the failure cannot be provoked.
        return Ok(());
    }
    let target = dir.join("project.md");
    fs::write(&target, b"original")?;

    fs::set_permissions(&dir.path, fs::Permissions::from_mode(0o555))?;
    let result = write_atomic(&target, b"new");
    fs::set_permissions(&dir.path, fs::Permissions::from_mode(0o755))?;

    let err = result.err().ok_or("write into a read-only dir succeeded")?;
    assert!(
        matches!(err, AtomicWriteError::PermissionDenied { .. }),
        "{err:?}"
    );
    assert_eq!(err.exit_code(), 1);
    assert_eq!(MedhaError::from(err).code(), 1);
    assert_eq!(fs::read(&target)?, b"original");
    assert!(temp_leftovers(&dir.path)?.is_empty());
    Ok(())
}

#[test]
fn invalid_paths_map_to_exit_2() -> TestResult {
    let dir = TestDir::new("invalid")?;
    fs::create_dir(dir.join("subdir"))?;

    let mut bad: Vec<PathBuf> = vec![
        dir.join("missing-sub").join("project.md"),
        dir.join("subdir"),
    ];
    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        bad.push(PathBuf::from(OsStr::from_bytes(b"/tmp/medha-nul\0byte.md")));
    }

    for path in &bad {
        let err = write_atomic(path, b"x")
            .err()
            .ok_or_else(|| format!("{} was accepted", path.display()))?;
        assert!(
            matches!(err, AtomicWriteError::InvalidPath { .. }),
            "{err:?}"
        );
        assert_eq!(err.exit_code(), 2, "{err}");
        assert_eq!(MedhaError::from(err).code(), 2);
    }
    assert!(temp_leftovers(&dir.path)?.is_empty());
    Ok(())
}

#[test]
fn concurrent_readers_never_observe_torn_or_truncated_writes() -> TestResult {
    const WRITES: usize = 200;
    const MIN_READS: usize = 50;

    let dir = TestDir::new("readers")?;
    let target = dir.join("project.md");
    let a = vec![b'A'; 4096];
    let b = vec![b'B'; 4096];
    fs::write(&target, &a)?;

    let done = AtomicBool::new(false);
    let outcome: Result<(), String> = std::thread::scope(|scope| {
        let readers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| -> Result<(), String> {
                    let mut reads = 0;
                    while reads < MIN_READS || !done.load(Ordering::Acquire) {
                        let seen = fs::read(&target).map_err(|e| format!("read failed: {e}"))?;
                        if seen != a && seen != b {
                            return Err(format!(
                                "torn read: {} bytes, first byte {:?}",
                                seen.len(),
                                seen.first()
                            ));
                        }
                        reads += 1;
                        // Windows denies the replace while a reader holds the
                        // file, and the writer gives up after ~0.5 s.
                        #[cfg(windows)]
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Ok(())
                })
            })
            .collect();

        let writer = scope.spawn(|| -> Result<(), String> {
            let mut result = Ok(());
            for i in 0..WRITES {
                let payload = if i % 2 == 0 { &a } else { &b };
                if let Err(e) = write_atomic(&target, payload) {
                    result = Err(format!("write {i} failed: {e}"));
                    break;
                }
            }
            // Always release the readers, even when the writer failed.
            done.store(true, Ordering::Release);
            result
        });

        let mut outcome = writer
            .join()
            .unwrap_or_else(|_| Err("writer thread panicked".to_owned()));
        for reader in readers {
            let result = reader
                .join()
                .unwrap_or_else(|_| Err("reader thread panicked".to_owned()));
            outcome = outcome.and(result);
        }
        outcome
    });
    outcome?;
    assert!(temp_leftovers(&dir.path)?.is_empty());
    Ok(())
}

#[test]
fn windows_sharing_violation_retry_backoff_helper() -> TestResult {
    let path = Path::new("project.md");
    let ms = |list: &[u64]| -> Vec<Duration> {
        list.iter().map(|&n| Duration::from_millis(n)).collect()
    };

    // A: three sharing violations, then success.
    let mut calls = 0;
    let mut delays = Vec::new();
    retry_on_sharing_violation(
        path,
        || {
            calls += 1;
            if calls <= 3 {
                Err(io::Error::from_raw_os_error(32))
            } else {
                Ok(())
            }
        },
        |d| delays.push(d),
    )?;
    assert_eq!(calls, 4);
    assert_eq!(delays, ms(&[10, 20, 40]));

    // B: access denied forever exhausts ten attempts.
    let mut calls = 0;
    let mut delays = Vec::new();
    let err = retry_on_sharing_violation(
        path,
        || {
            calls += 1;
            Err(io::Error::from_raw_os_error(5))
        },
        |d| delays.push(d),
    )
    .err()
    .ok_or("retry loop never gave up")?;
    assert!(
        matches!(err, AtomicWriteError::SharingViolation { attempts: 10, .. }),
        "{err:?}"
    );
    assert_eq!(calls, 10);
    assert_eq!(err.exit_code(), 1);
    assert_eq!(MedhaError::from(err).code(), 1);
    assert_eq!(delays, ms(&[10, 20, 40, 80, 80, 80, 80, 80, 80]));

    // C: a cross-device error is not retried.
    let mut delays = Vec::new();
    let err = retry_on_sharing_violation(
        path,
        || Err(io::Error::new(io::ErrorKind::CrossesDevices, "exdev")),
        |d| delays.push(d),
    )
    .err()
    .ok_or("cross-device error was swallowed")?;
    assert!(
        matches!(err, AtomicWriteError::CrossDevice { .. }),
        "{err:?}"
    );
    assert_eq!(err.exit_code(), 1);
    assert!(delays.is_empty());
    Ok(())
}
