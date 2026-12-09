//! Who holds the lock: the metadata, where it is stored, and how it reads.
//!
//! The metadata lives in `<hash>.holder.json`, never in `<hash>.lock`. On
//! Windows `LockFileEx` is mandatory and covers the whole file, so a reader of
//! the lock file itself would fail with `ERROR_LOCK_VIOLATION` while it is
//! held. The sidecar is replaced atomically (temp file plus rename), so a
//! reader sees the old or the new record, never a torn one.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::hash::{excl_path, holder_path};
use super::stale::{StaleVerdict, assess_stale, mtime_age_secs};

/// The record of one acquisition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HolderInfo {
    pub pid: u32,
    pub hostname: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot_id: Option<String>,
    pub cmd: String,
    /// `YYYY-MM-DD HH:MM` from the injected clock.
    pub started_at: String,
    /// Unix epoch seconds, from the system clock.
    pub started_epoch: u64,
    /// The canonical vault root.
    pub vault: String,
    /// Unique per acquisition: `{pid}-{seq}-{nanos}`.
    pub token: String,
}

static HOSTNAME: OnceLock<String> = OnceLock::new();
static BOOT_ID: OnceLock<Option<String>> = OnceLock::new();
static SEQ: AtomicU64 = AtomicU64::new(0);

/// Next process-wide sequence number, for tokens and temp file names.
pub(crate) fn next_seq() -> u64 {
    SEQ.fetch_add(1, Ordering::Relaxed)
}

/// Seconds since the Unix epoch.
pub(crate) fn epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// A token no other acquisition will reuse: `{pid}-{seq}-{nanos}`.
pub(crate) fn new_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    format!("{}-{}-{nanos}", std::process::id(), next_seq())
}

fn first_line(path: &str) -> Option<String> {
    fs::read_to_string(path)
        .ok()?
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

/// This machine's name, as the holder records and compares it.
#[must_use]
pub fn local_hostname() -> String {
    HOSTNAME.get_or_init(detect_hostname).clone()
}

fn detect_hostname() -> String {
    #[cfg(target_os = "linux")]
    if let Some(name) = first_line("/proc/sys/kernel/hostname") {
        return name;
    }
    #[cfg(unix)]
    if let Some(name) = first_line("/etc/hostname") {
        return name;
    }
    let var = if cfg!(windows) {
        "COMPUTERNAME"
    } else {
        "HOSTNAME"
    };
    if let Some(name) = std::env::var(var)
        .ok()
        .filter(|name| !name.trim().is_empty())
    {
        return name.trim().to_owned();
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    if let Ok(out) = std::process::Command::new("hostname").output() {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !name.is_empty() {
            return name;
        }
    }
    "unknown".to_owned()
}

/// The kernel's boot identifier (Linux only); it changes on every reboot, which
/// is how a lock left by a previous boot is told from one held now.
#[must_use]
pub fn local_boot_id() -> Option<String> {
    BOOT_ID.get_or_init(detect_boot_id).clone()
}

fn detect_boot_id() -> Option<String> {
    if cfg!(target_os = "linux") {
        first_line("/proc/sys/kernel/random/boot_id")
    } else {
        None
    }
}

/// The record for an acquisition made now by this process.
pub(crate) fn current_holder(cmd: &str, started_at: String, vault: &Path) -> HolderInfo {
    HolderInfo {
        pid: std::process::id(),
        hostname: local_hostname(),
        boot_id: local_boot_id(),
        cmd: cmd.to_owned(),
        started_at,
        started_epoch: epoch_secs(),
        vault: vault.display().to_string(),
        token: new_token(),
    }
}

/// Replace `<hash>.holder.json` atomically.
pub(crate) fn write_holder(lock_path: &Path, holder: &HolderInfo) -> io::Result<()> {
    let target = holder_path(lock_path);
    let stem = target
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = target.with_file_name(format!("{stem}.{}.{}.tmp", std::process::id(), next_seq()));
    let mut json = serde_json::to_vec(holder).map_err(io::Error::other)?;
    json.push(b'\n');
    let written = fs::File::create(&tmp)
        .and_then(|mut file| file.write_all(&json).and_then(|()| file.flush()))
        .and_then(|()| fs::rename(&tmp, &target));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// Parse a holder record; `None` for a missing, empty or corrupt file.
pub(crate) fn read_holder_file(path: &Path) -> Option<HolderInfo> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The best available record of whoever holds `lock_path`.
///
/// The `.lock.excl` sentinel is authoritative while it exists (it is removed
/// on release); then the sidecar; then, as a last resort, the lock file itself.
pub(crate) fn read_holder(lock_path: &Path) -> Option<HolderInfo> {
    read_holder_file(&excl_path(lock_path))
        .or_else(|| read_holder_file(&holder_path(lock_path)))
        .or_else(|| read_holder_file(lock_path))
}

/// The "held by ..." part of the timeout message.
pub(crate) fn describe_holder(lock_path: &Path, holder: Option<&HolderInfo>) -> String {
    let local_host = local_hostname();
    let sentinel = diagnostic_sentinel(lock_path);
    let Some(holder) = holder else {
        return match mtime_age_secs(&sentinel) {
            Some(age) => format!("held by unknown, mtime age {age}s"),
            None => "held by unknown".to_owned(),
        };
    };
    let extra = if holder.hostname != local_host {
        ", remote host".to_owned()
    } else if matches!(
        assess_stale(
            Some(holder),
            &sentinel,
            &local_host,
            local_boot_id().as_deref()
        ),
        StaleVerdict::ProvablyDead { .. }
    ) {
        ", pid dead".to_owned()
    } else if holder.started_at.is_empty() {
        mtime_age_secs(&sentinel).map_or_else(String::new, |age| format!(", age {age}s"))
    } else {
        String::new()
    };
    format!(
        "held by pid {} on {}, cmd \"{}\", since {}{extra}",
        holder.pid, holder.hostname, holder.cmd, holder.started_at
    )
}

/// The file whose mtime stands in for the lock's age: the sentinel while there
/// is one, else the sidecar, else the lock file.
fn diagnostic_sentinel(lock_path: &Path) -> PathBuf {
    [excl_path(lock_path), holder_path(lock_path)]
        .into_iter()
        .find(|path| path.exists())
        .unwrap_or_else(|| lock_path.to_path_buf())
}
