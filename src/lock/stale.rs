//! Is a recorded holder gone? Only ever asked about the `.lock.excl` fallback
//! and for diagnostics: with the kernel lock the OS is the sole authority.
//!
//! Age never authorises breaking a lock. `mtime` only decorates messages.

use std::path::Path;
use std::time::SystemTime;

use super::holder::HolderInfo;

/// A freshly created, still empty `.lock.excl` is a writer mid-acquire; it is
/// reported as such rather than as a lock of unknown age.
pub const HALF_WRITTEN_GRACE_SECS: u64 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessLiveness {
    Alive,
    Dead,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaleVerdict {
    /// The holder is running here.
    Live,
    /// The holder is gone on this machine; the only verdict that allows a reclaim.
    ProvablyDead { reason: String },
    /// The holder is on another machine; local checks say nothing about it.
    RemoteHost { hostname: String },
    /// Not enough to tell. Never reclaimed.
    Indeterminate {
        reason: String,
        age_secs: Option<u64>,
    },
}

/// Seconds since `path` was last modified; a last-resort diagnostic.
#[must_use]
pub fn mtime_age_secs(path: &Path) -> Option<u64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    SystemTime::now()
        .duration_since(modified)
        .ok()
        .map(|age| age.as_secs())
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

/// Judge `holder`, the record found at `sentinel_path`, from this machine.
///
/// Rules, in order: no record is indeterminate; another host is never judged;
/// a different boot id means the host rebooted; then the pid decides. A live
/// pid is `Live` however old the record is.
#[must_use]
pub fn assess_stale(
    holder: Option<&HolderInfo>,
    sentinel_path: &Path,
    local_host: &str,
    local_boot: Option<&str>,
) -> StaleVerdict {
    let age_secs = mtime_age_secs(sentinel_path);
    let Some(holder) = holder else {
        let reason = match age_secs {
            Some(age) if age < HALF_WRITTEN_GRACE_SECS => {
                "no holder record yet (a writer is mid-acquire)".to_owned()
            }
            _ => "no readable holder record".to_owned(),
        };
        return StaleVerdict::Indeterminate { reason, age_secs };
    };
    if holder.hostname != local_host {
        return StaleVerdict::RemoteHost {
            hostname: holder.hostname.clone(),
        };
    }
    if let (Some(recorded), Some(current)) = (holder.boot_id.as_deref(), local_boot)
        && recorded != current
    {
        return StaleVerdict::ProvablyDead {
            reason: "boot_id mismatch (host rebooted)".to_owned(),
        };
    }
    match check_pid_liveness(holder.pid) {
        ProcessLiveness::Dead => StaleVerdict::ProvablyDead {
            reason: format!("pid {} is gone", holder.pid),
        },
        ProcessLiveness::Alive => StaleVerdict::Live,
        ProcessLiveness::Unknown => StaleVerdict::Indeterminate {
            reason: "cannot verify pid liveness on this platform".to_owned(),
            age_secs,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holder(pid: u32, host: &str, boot: Option<&str>) -> HolderInfo {
        HolderInfo {
            pid,
            hostname: host.to_owned(),
            boot_id: boot.map(str::to_owned),
            cmd: "x".to_owned(),
            started_at: "2020-01-01 00:00".to_owned(),
            started_epoch: 1_577_836_800,
            vault: "/v".to_owned(),
            token: "t".to_owned(),
        }
    }

    #[test]
    fn no_record_is_indeterminate() {
        let verdict = assess_stale(None, Path::new("/nonexistent/x.excl"), "h", None);
        assert!(matches!(verdict, StaleVerdict::Indeterminate { .. }));
    }

    #[test]
    fn another_host_is_never_judged() {
        let verdict = assess_stale(
            Some(&holder(1, "elsewhere", None)),
            Path::new("/nonexistent"),
            "h",
            None,
        );
        assert_eq!(
            verdict,
            StaleVerdict::RemoteHost {
                hostname: "elsewhere".to_owned()
            }
        );
    }

    #[test]
    fn a_different_boot_is_dead_and_pid_zero_is_dead() {
        let verdict = assess_stale(
            Some(&holder(std::process::id(), "h", Some("old"))),
            Path::new("/nonexistent"),
            "h",
            Some("new"),
        );
        assert!(matches!(verdict, StaleVerdict::ProvablyDead { .. }));
        assert_eq!(check_pid_liveness(0), ProcessLiveness::Dead);
    }

    #[cfg(unix)]
    #[test]
    fn this_process_is_alive_whatever_its_age() {
        let verdict = assess_stale(
            Some(&holder(std::process::id(), "h", None)),
            Path::new("/nonexistent"),
            "h",
            None,
        );
        assert_eq!(verdict, StaleVerdict::Live);
    }
}
