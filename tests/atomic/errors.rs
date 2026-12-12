//! Every failure path maps to an exit code and leaves the original file and no temp behind.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use medha::atomic::{AtomicWriteError, retry_on_sharing_violation, write_atomic};
use medha::error::MedhaError;

use super::{TestDir, TestResult, temp_leftovers};

#[cfg(unix)]
#[test]
fn permission_denied_on_readonly_dir_leaves_original_intact() -> TestResult {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let dir = TestDir::new("readonly")?;
    if fs::metadata(&dir.path)?.uid() == 0 {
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
fn windows_sharing_violation_retry_backoff_helper() -> TestResult {
    let path = Path::new("project.md");
    let ms = |list: &[u64]| -> Vec<Duration> {
        list.iter().map(|&n| Duration::from_millis(n)).collect()
    };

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
