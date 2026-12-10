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

#[cfg(not(unix))]
fn liveness_impl(_pid: u32) -> ProcessLiveness {
    ProcessLiveness::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_zero_is_dead_and_this_process_is_alive() {
        assert_eq!(check_pid_liveness(0), ProcessLiveness::Dead);
        #[cfg(unix)]
        assert_eq!(
            check_pid_liveness(std::process::id()),
            ProcessLiveness::Alive
        );
    }
}
