//! The directory protocol: names, owners, and moving a stale lock aside.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::lock::error::LockError;
use crate::lock::stale::Seen;

use super::LockOptions;

/// `started + timeout`, clamped so an absurd `--wait` cannot overflow `Instant`.
pub(super) fn deadline_after(started: Instant, timeout: Duration) -> Instant {
    const TEN_YEARS: Duration = Duration::from_secs(10 * 365 * 24 * 3600);
    started
        .checked_add(timeout)
        .unwrap_or_else(|| started + TEN_YEARS)
}

fn epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |age| age.as_secs())
}

/// `<lock>.<what>.<pid>.<n>`: a name no other process or call of ours picks.
pub(super) fn sibling(lock: &Path, what: &str) -> PathBuf {
    let mut name = lock.as_os_str().to_owned();
    name.push(format!(".{what}.{}", new_token()));
    PathBuf::from(name)
}

pub(super) fn new_token() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |age| age.subsec_nanos());
    format!(
        "{}.{nanos}.{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

/// Fill the fresh directory and check nobody reclaimed it meanwhile. A failure
/// removes the directory so the name is free again.
pub(super) fn write_owner(lock: &Path, token: &str) -> bool {
    let written = fs::write(lock.join("pid"), format!("{}\n", std::process::id()))
        .and_then(|()| fs::write(lock.join("started"), format!("{}\n", epoch_secs())))
        .and_then(|()| fs::write(lock.join("owner"), format!("{token}\n")));
    let ours = written.is_ok()
        && fs::read_to_string(lock.join("owner")).is_ok_and(|text| text.trim() == token);
    if written.is_err() {
        let _ = fs::remove_dir_all(lock);
    }
    ours
}

/// Move a stale lock aside and delete it, but only the one that was inspected:
/// a live writer may have replaced it between the inspection and the move.
pub(super) fn reclaim(lock: &Path, seen: &Seen) -> bool {
    let aside = sibling(lock, "stale");
    if fs::rename(lock, &aside).is_err() {
        return false;
    }
    if Seen::stamp(&aside) != seen.stamp {
        if !lock.exists() {
            let _ = fs::rename(&aside, lock);
        }
        return false;
    }
    let _ = fs::remove_dir_all(&aside);
    let pid = seen
        .pid
        .map_or_else(|| "unknown".to_owned(), |pid| pid.to_string());
    eprintln!(
        "medha: reclaimed stale lock {} (pid {pid} is gone, age {}s)",
        lock.display(),
        seen.age_secs
    );
    true
}

pub(super) fn holder_pid(lock: &Path) -> String {
    fs::read_to_string(lock.join("pid"))
        .map(|text| text.trim().to_owned())
        .ok()
        .filter(|pid| !pid.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

pub(super) fn timeout_error(lock: &Path, options: &LockOptions) -> LockError {
    LockError::Timeout {
        path: lock.to_path_buf(),
        timeout_secs: options.timeout.as_secs(),
        holder: holder_pid(lock),
    }
}

pub(super) fn interrupt_error() -> LockError {
    LockError::Interrupted {
        context: "waiting for or holding the vault lock".to_owned(),
    }
}
