//! Is the holder of a lock directory gone? Only a dead (or absent) owner that has
//! sat for the grace period is stale; a running pid never is, however old.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessLiveness {
    Alive,
    Dead,
    Unknown,
}

/// A stale lock as it was inspected.
pub struct Seen {
    pub pid: Option<u32>,
    pub age_secs: u64,
    /// What identifies this lock: a fresh one that replaced it differs.
    pub stamp: (String, Option<SystemTime>),
}

impl Seen {
    pub fn stamp(dir: &Path) -> (String, Option<SystemTime>) {
        let pid = fs::read_to_string(dir.join("pid")).unwrap_or_default();
        let mtime = fs::metadata(dir).and_then(|meta| meta.modified()).ok();
        (pid.trim().to_owned(), mtime)
    }
}

fn digits(text: &str) -> Option<u64> {
    let text = text.trim();
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())?
}

/// `Some` when the lock at `lock` is stale: no running owner and at least
/// `grace_secs` old. The age is `started`, else the directory's mtime, so a writer
/// between its `mkdir` and its `pid` file is not mistaken for a dead one.
#[must_use]
pub fn inspect(lock: &Path, grace_secs: u64) -> Option<Seen> {
    let stamp = Seen::stamp(lock);
    let pid = digits(&stamp.0).and_then(|pid| u32::try_from(pid).ok());
    let started = fs::read_to_string(lock.join("started"))
        .ok()
        .and_then(|text| digits(&text))
        .or_else(|| {
            let mtime = stamp.1?.duration_since(UNIX_EPOCH).ok()?;
            Some(mtime.as_secs())
        })?;
    if pid.is_some_and(|pid| check_pid_liveness(pid) != ProcessLiveness::Dead) {
        return None;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let age_secs = now.saturating_sub(started);
    (age_secs >= grace_secs).then_some(Seen {
        pid,
        age_secs,
        stamp,
    })
}

/// Whether process `pid` exists on this machine.
#[must_use]
pub fn check_pid_liveness(pid: u32) -> ProcessLiveness {
    if pid == 0 {
        return ProcessLiveness::Dead;
    }
    liveness_impl(pid)
}

#[cfg(target_os = "linux")]
fn liveness_impl(pid: u32) -> ProcessLiveness {
    use std::io::ErrorKind;

    if !Path::new("/proc/self").exists() {
        // /proc is not mounted: nothing can be said.
        return ProcessLiveness::Unknown;
    }
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Err(err) => match err.kind() {
            ErrorKind::NotFound => ProcessLiveness::Dead,
            ErrorKind::PermissionDenied => ProcessLiveness::Alive,
            _ => ProcessLiveness::Unknown,
        },
        // `comm` may hold spaces and parentheses, so the state is the character
        // after the last ") ".
        Ok(contents) => match contents.rfind(')').and_then(|at| contents.get(at + 1..)) {
            Some(rest) => match rest.trim_start().chars().next() {
                Some('Z' | 'X' | 'x') => ProcessLiveness::Dead,
                Some(_) => ProcessLiveness::Alive,
                None => ProcessLiveness::Unknown,
            },
            None => ProcessLiveness::Unknown,
        },
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
fn liveness_impl(pid: u32) -> ProcessLiveness {
    let Ok(out) = std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .output()
    else {
        return ProcessLiveness::Unknown;
    };
    if out.status.success() {
        return ProcessLiveness::Alive;
    }
    let stderr = String::from_utf8_lossy(&out.stderr).to_lowercase();
    if stderr.contains("no such process") {
        ProcessLiveness::Dead
    } else if stderr.contains("not permitted") {
        ProcessLiveness::Alive
    } else {
        ProcessLiveness::Unknown
    }
}

#[cfg(windows)]
fn liveness_impl(pid: u32) -> ProcessLiveness {
    use std::ffi::c_void;

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x0000_1000;
    const STILL_ACTIVE: u32 = 259;
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_INVALID_PARAMETER: i32 = 87;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(desired_access: u32, inherit_handle: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(process: *mut c_void, exit_code: *mut u32) -> i32;
        fn CloseHandle(object: *mut c_void) -> i32;
    }

    // SAFETY: a pid is a plain integer; the handle is checked for null before
    // use and every handle opened here is closed on the same path.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return match std::io::Error::last_os_error().raw_os_error() {
            Some(ERROR_INVALID_PARAMETER) => ProcessLiveness::Dead,
            Some(ERROR_ACCESS_DENIED) => ProcessLiveness::Alive,
            _ => ProcessLiveness::Unknown,
        };
    }
    let mut exit_code = 0u32;
    let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        return ProcessLiveness::Unknown;
    }
    // An exited process keeps its pid while a handle to it is open, so the exit
    // code, not `OpenProcess` succeeding, is what says it is gone.
    if exit_code == STILL_ACTIVE {
        ProcessLiveness::Alive
    } else {
        ProcessLiveness::Dead
    }
}

#[cfg(all(not(unix), not(windows)))]
fn liveness_impl(_pid: u32) -> ProcessLiveness {
    ProcessLiveness::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_zero_is_dead_and_this_process_is_alive() {
        assert_eq!(check_pid_liveness(0), ProcessLiveness::Dead);
        assert_eq!(
            check_pid_liveness(std::process::id()),
            ProcessLiveness::Alive
        );
    }
}
