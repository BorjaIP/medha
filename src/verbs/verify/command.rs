//! The acceptance command as a child process: a deadline, and a log that keeps its order.

use std::ffi::OsString;
use std::fs::File;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::error::MedhaError;
use crate::lock;
use crate::verbs::{POLL, kill_tree, shell};

const ENV_TIMEOUT: &str = "MEDHA_VERIFY_TIMEOUT";
const DEFAULT_TIMEOUT_SECS: u64 = 1800;
/// What `timeout` exits with when it kills the command.
const TIMED_OUT: i32 = 124;
pub(super) fn timeout_secs(env: &dyn Fn(&str) -> Option<OsString>) -> u64 {
    env(ENV_TIMEOUT)
        .and_then(|value| value.into_string().ok())
        .and_then(|text| text.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .unwrap_or(DEFAULT_TIMEOUT_SECS)
}

/// Run `line` in `dir` with both streams going to `log`, so their order is the command's own.
pub(super) fn run_command(line: &str, dir: &Path, log: File, secs: u64) -> Result<i32, MedhaError> {
    let mut command = shell(line);
    command
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            log.try_clone()
                .map_err(|err| MedhaError::Failure(err.to_string()))?,
        ))
        .stderr(Stdio::from(log));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|err| {
        MedhaError::Failure(format!("cannot start the acceptance command: {err}"))
    })?;
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.code().unwrap_or(1)),
            Ok(None) if lock::is_interrupted() => {
                kill_tree(&mut child);
                return Err(MedhaError::Interrupted("interrupted".to_owned()));
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            Ok(None) | Err(_) => {
                kill_tree(&mut child);
                return Ok(TIMED_OUT);
            }
        }
    }
}
