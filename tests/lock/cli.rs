use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use medha::error::MedhaError;
use medha::lock::LockError;

use super::{Scratch, TestResult, code, medha, text};

#[test]
fn scope_path_and_timeout_validation() -> TestResult {
    let scratch = Scratch::new("scope")?;
    let locks = scratch.path().join("locks");
    let atlas = scratch.dir("vault/medha/atlas")?;
    let other = scratch.dir("vault/medha/other")?;
    let plain = scratch.dir("plain")?;
    fs::write(atlas.join("project.md"), b"# atlas\n")?;

    let path_of = |target: &Path| -> Result<String, Box<dyn Error>> {
        let out = medha(&locks).args(["lock", "path"]).arg(target).output()?;
        assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);
        Ok(text(&out.stdout)?.to_owned())
    };
    let shared = path_of(&atlas)?;
    assert_eq!(shared, path_of(&other)?);
    assert_eq!(shared, path_of(&atlas.join("project.md"))?);
    assert_ne!(shared, path_of(&plain)?);
    assert!(shared.ends_with(".lock\n"));
    assert!(!locks.exists(), "`lock path` creates nothing");

    let out = medha(&locks)
        .args(["lock", "path"])
        .arg(scratch.path().join("missing"))
        .output()?;
    assert_eq!(code(&out)?, 2);

    let out = medha(&locks)
        .env("MEDHA_LOCK_TIMEOUT", "lots")
        .args(["lock", "run"])
        .arg(&plain)
        .args(["--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 2);
    assert!(text(&out.stderr)?.contains("invalid MEDHA_LOCK_TIMEOUT"));

    let out = medha(&locks)
        .env("MEDHA_LOCK_TIMEOUT", "lots")
        .args(["--wait", "0", "lock", "run"])
        .arg(&plain)
        .args(["--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);
    #[cfg(unix)]
    {
        let out = medha(&locks)
            .args(["lock", "run"])
            .arg(&plain)
            .args(["--", "sh", "-c", "exit 7"])
            .output()?;
        assert_eq!(code(&out)?, 7);
    }
    Ok(())
}

#[test]
fn every_lock_error_keeps_its_exit_code() {
    let path = PathBuf::from("/x");
    let all = [
        LockError::Timeout {
            path: path.clone(),
            timeout_secs: 1,
            holder: "unknown".to_owned(),
        },
        LockError::InvalidPath {
            path: path.clone(),
            reason: "r".to_owned(),
        },
        LockError::InvalidTimeout {
            origin: "--wait",
            value: "v".to_owned(),
        },
        LockError::LockDirUnresolvable {
            reason: "r".to_owned(),
        },
        LockError::LockDirUnwritable {
            lock_dir: path.clone(),
            reason: "r".to_owned(),
        },
        LockError::Io {
            path,
            reason: "r".to_owned(),
        },
        LockError::Interrupted {
            context: "c".to_owned(),
        },
    ];
    for (err, want) in all.into_iter().zip([3, 2, 2, 2, 2, 1, 130]) {
        assert_eq!(err.exit_code(), want, "{err}");
        assert_eq!(MedhaError::from(err.clone()).code(), want, "{err}");
    }
}
