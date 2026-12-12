//! The atomic writer: byte-exact persistence, metadata preservation and lock-free
//! reader safety.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use medha::atomic::{
    TEMP_PREFIX, TEMP_SUFFIX, WriteOptions, WriteReport, write_atomic, write_atomic_with_options,
};
use medha::ledger::Document;

mod errors;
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
                        #[cfg(windows)]
                        std::thread::sleep(std::time::Duration::from_millis(1));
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
