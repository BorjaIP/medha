//! Fault injection and the deterministic kill-mid-write test.
//! Runs only with `--features test-failpoints`.

use std::error::Error;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use medha::atomic::failpoint::{self, FailpointAction, FailpointSite};
use medha::atomic::{
    AtomicWriteError, ExpectedTarget, TEMP_PREFIX, TEMP_SUFFIX, WriteOptions, WriteStage,
    write_atomic, write_atomic_with_options,
};
use medha::error::MedhaError;

type TestResult = Result<(), Box<dyn Error>>;

const KILL_TARGET_ENV: &str = "MEDHA_KILL_TARGET";
const CHILD_PAYLOAD: &[u8] = b"child-replacement-payload-never-fully-renamed\n";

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

    // A: EXDEV at the rename.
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

    // B: EACCES at the rename.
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

    // An external writer replaces the file between our read and our rename.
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

    // A create-only write loses to a file that appears first.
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

/// Child half of the kill test. Ignored so a plain run skips it; the parent
/// test re-executes this binary to run it.
#[test]
#[ignore = "child process of kill_process_mid_write_*; run only by that test"]
fn kill_mid_write_child_helper() -> TestResult {
    let Some(target) = std::env::var_os(KILL_TARGET_ENV) else {
        return Ok(());
    };
    let target = PathBuf::from(target);
    let _guard = failpoint::install(|site| {
        if let FailpointSite::MidWrite { tmp_path, .. } = site {
            // Half the bytes are on disk. Announce it, then park on stdin
            // until the parent kills us: no sleeps, no timer race.
            println!("READY {}", tmp_path.display());
            let _ = io::stdout().flush();
            let mut byte = [0u8; 1];
            let _ = io::stdin().read(&mut byte);
        }
        FailpointAction::Continue
    });
    write_atomic(&target, CHILD_PAYLOAD)?;
    Ok(())
}

/// Kills and reaps the child on drop so a failed assertion never leaks it.
struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `~syncthing~medha-<digits>-<8 lowercase hex>.tmp`, returning the pid digits.
fn temp_name_pid(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let middle = name.strip_prefix(TEMP_PREFIX)?.strip_suffix(TEMP_SUFFIX)?;
    let (pid, rand) = middle.split_once('-')?;
    let hex = rand.len() == 8 && rand.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let digits = !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit());
    (hex && digits).then(|| pid.to_owned())
}

#[test]
fn kill_process_mid_write_leaves_original_intact_and_next_write_sweeps_orphan() -> TestResult {
    let dir = TestDir::new("kill")?;
    let target = dir.join("project.md");
    let original: &[u8] = b"original-before-sigkill\n";
    fs::write(&target, original)?;

    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "kill_mid_write_child_helper",
            "--ignored",
            "--nocapture",
        ])
        .env(KILL_TARGET_ENV, &target)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().ok_or("child stdout was not piped")?;
    let pid = child.id();
    // Keep stdin open (inside the guard) so the child blocks on it.
    let mut child = ChildGuard(child);

    // Skip libtest's own banner lines until the child's barrier.
    let mut tmp_path = None;
    for line in BufReader::new(stdout).lines() {
        if let Some(rest) = line?.strip_prefix("READY ") {
            tmp_path = Some(PathBuf::from(rest.trim_end_matches(['\r', '\n'])));
            break;
        }
    }
    let tmp_path = tmp_path.ok_or("child exited before reaching the mid-write barrier")?;

    // Deterministic from here: half the payload sits in the temp file and
    // the rename has not happened.
    assert_eq!(
        temp_name_pid(&tmp_path),
        Some(pid.to_string()),
        "{tmp_path:?}"
    );
    let partial = fs::read(&tmp_path)?;
    assert!(
        !partial.is_empty() && partial.len() < CHILD_PAYLOAD.len(),
        "expected a partial write, found {} bytes",
        partial.len()
    );

    child.0.kill()?;
    let status = child.0.wait()?;
    assert!(!status.success());

    assert_eq!(fs::read(&target)?, original, "original was touched");
    assert!(tmp_path.exists(), "orphan should survive the kill");

    let report = write_atomic_with_options(
        &target,
        b"recovered-after-crash\n",
        &WriteOptions {
            expected: ExpectedTarget::ExactBytes(original),
            sweep_stale_age: Some(Duration::ZERO),
        },
    )?;
    assert!(report.swept_temps >= 1, "{report:?}");
    assert!(!tmp_path.exists());
    assert_eq!(fs::read(&target)?, b"recovered-after-crash\n");
    assert!(temp_leftovers(&dir.path)?.is_empty());
    Ok(())
}
