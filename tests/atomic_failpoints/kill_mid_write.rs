use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use medha::atomic::failpoint::{self, FailpointAction, FailpointSite};
use medha::atomic::{
    ExpectedTarget, TEMP_PREFIX, TEMP_SUFFIX, WriteOptions, write_atomic, write_atomic_with_options,
};

use super::{TestDir, TestResult, temp_leftovers};

const KILL_TARGET_ENV: &str = "MEDHA_KILL_TARGET";
const CHILD_PAYLOAD: &[u8] = b"child-replacement-payload-never-fully-renamed\n";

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
            "kill_mid_write::kill_mid_write_child_helper",
            "--ignored",
            "--nocapture",
        ])
        .env(KILL_TARGET_ENV, &target)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().ok_or("child stdout was not piped")?;
    let pid = child.id();
    let mut child = ChildGuard(child);

    let mut tmp_path = None;
    for line in BufReader::new(stdout).lines() {
        if let Some(rest) = line?.strip_prefix("READY ") {
            tmp_path = Some(PathBuf::from(rest.trim_end_matches(['\r', '\n'])));
            break;
        }
    }
    let tmp_path = tmp_path.ok_or("child exited before reaching the mid-write barrier")?;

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
