//! Taking, holding and releasing the vault lock.
//!
//! The lock is the directory
//! `<lock dir>/<cksum>.lock`, created with `mkdir` (atomic, and it fails when the
//! name exists on every local filesystem). `pid`, `started` and an `owner` token
//! go inside. A lock whose pid is gone and which has sat for the grace period is
//! stale and is moved aside; a running pid is never stale, however old.
//!
//! Inside one process a table keyed by lock path adds re-entrancy for the owning
//! thread and a condition variable for the others; a child started by
//! `medha lock run` is let through by a verified `MEDHA_LOCK_HELD` /
//! `MEDHA_LOCK_PID` pair.
//!
//! The table lives in `table`, the directory protocol in `dir` and the child
//! process in `child`.

mod child;
mod dir;
mod table;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::lock::error::LockError;
use crate::lock::hash::{lock_file_for, resolve_lock_dir, resolve_vault_root};
use crate::lock::signal::is_interrupted;
use crate::lock::stale::inspect;

use dir::{
    deadline_after, holder_pid, interrupt_error, new_token, reclaim, sibling, timeout_error,
    write_owner,
};
use table::{claim_slot, lock_entries, nap, register, table};

pub use child::run_under_lock;

pub const DEFAULT_TIMEOUT_SECS: u64 = 10;
pub const ENV_LOCK_TIMEOUT: &str = "MEDHA_LOCK_TIMEOUT";
pub const ENV_LOCK_DEBUG: &str = "MEDHA_LOCK_DEBUG";
pub const ENV_LOCK_GRACE: &str = "MEDHA_LOCK_GRACE_SECONDS";
pub const ENV_LOCK_HELD: &str = "MEDHA_LOCK_HELD";
pub const ENV_LOCK_PID: &str = "MEDHA_LOCK_PID";

/// Seconds an ownerless or dead-owner lock is given before it is called stale: the
/// window between a writer's `mkdir` and its `pid` file must not look abandoned.
const DEFAULT_GRACE_SECS: u64 = 2;
/// Pause between attempts, and so the longest an interrupt waits to be seen.
pub(super) const NAP: Duration = Duration::from_millis(20);

#[derive(Debug, Clone)]
pub struct LockOptions {
    pub timeout: Duration,
    pub grace_secs: u64,
    /// `MEDHA_LOCK_DEBUG=1`: print acquire and release lines.
    pub debug: bool,
}

impl LockOptions {
    /// Options from the environment and an optional `--wait` value.
    ///
    /// # Errors
    /// [`LockError::InvalidTimeout`] when the timeout is not whole seconds.
    pub fn from_env(
        env: &dyn Fn(&str) -> Option<OsString>,
        wait: Option<&str>,
    ) -> Result<Self, LockError> {
        let grace = env(ENV_LOCK_GRACE).and_then(|value| parse_seconds(&value.to_string_lossy()));
        Ok(Self {
            timeout: resolve_timeout(wait, env)?,
            grace_secs: grace.unwrap_or(DEFAULT_GRACE_SECS),
            debug: env(ENV_LOCK_DEBUG).is_some_and(|value| value == "1"),
        })
    }
}

/// An active per-vault exclusive lock. Not `Clone`: dropping it is the release.
#[derive(Debug)]
pub struct VaultLockGuard {
    lock_path: PathBuf,
    /// Inherited from a parent `medha lock run`; dropping releases nothing.
    borrowed: bool,
    debug: bool,
}

impl VaultLockGuard {
    #[must_use]
    pub fn lock_path(&self) -> &Path {
        &self.lock_path
    }
}

impl Drop for VaultLockGuard {
    /// Never panics. Removes the directory only while it still carries our token.
    fn drop(&mut self) {
        if self.borrowed {
            return;
        }
        let (entries, changed) = table();
        let token = {
            let mut entries = lock_entries(entries);
            match entries.get_mut(&self.lock_path) {
                Some(entry) if entry.depth > 1 => {
                    entry.depth -= 1;
                    return;
                }
                Some(_) => entries.remove(&self.lock_path).map(|entry| entry.token),
                None => return,
            }
        };
        if let Some(token) = token
            && fs::read_to_string(self.lock_path.join("owner"))
                .is_ok_and(|text| text.trim() == token)
        {
            let aside = sibling(&self.lock_path, "released");
            if fs::rename(&self.lock_path, &aside).is_ok() {
                let _ = fs::remove_dir_all(aside);
            }
        }
        changed.notify_all();
        if self.debug {
            eprintln!("medha: released {}", self.lock_path.display());
        }
    }
}

fn parse_seconds(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// `--wait`, else `MEDHA_LOCK_TIMEOUT`, else ten seconds.
///
/// A present `--wait` means the environment is not read, so a valid flag beats
/// a bad variable. An empty variable counts as unset.
///
/// # Errors
/// [`LockError::InvalidTimeout`] unless the value is plain ASCII digits.
pub fn resolve_timeout(
    flag: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Duration, LockError> {
    let (origin, text) = match flag {
        Some(text) => ("--wait", text.to_owned()),
        None => match env(ENV_LOCK_TIMEOUT).filter(|value| !value.is_empty()) {
            None => return Ok(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
            Some(value) => (ENV_LOCK_TIMEOUT, value.to_string_lossy().into_owned()),
        },
    };
    parse_seconds(&text)
        .map(Duration::from_secs)
        .ok_or(LockError::InvalidTimeout {
            origin,
            value: text,
        })
}

/// Take the lock of the vault that owns `vault`, waiting up to `options.timeout`.
///
/// # Errors
/// [`LockError::Timeout`] when it stays contended, [`LockError::Interrupted`]
/// on a signal, and the path and I/O variants otherwise.
pub fn acquire_with(
    vault: &Path,
    options: &LockOptions,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VaultLockGuard, LockError> {
    let root = resolve_vault_root(vault)?;
    let lock_dir = resolve_lock_dir(env)?;
    let lock_path = lock_file_for(&root, &lock_dir);
    let guard = |borrowed| VaultLockGuard {
        lock_path: lock_path.clone(),
        borrowed,
        debug: options.debug,
    };

    if inherited(&lock_path, env) {
        return Ok(guard(true));
    }
    fs::create_dir_all(&lock_dir).map_err(|err| LockError::LockDirUnwritable {
        lock_dir: lock_dir.clone(),
        reason: err.to_string(),
    })?;

    let deadline = deadline_after(Instant::now(), options.timeout);
    let token = new_token();
    loop {
        if is_interrupted() {
            return Err(interrupt_error());
        }
        if claim_slot(&lock_path, options, deadline)? {
            return Ok(guard(false));
        }
        match fs::create_dir(&lock_path) {
            Ok(()) => {
                if write_owner(&lock_path, &token) {
                    register(&lock_path, token);
                    if options.debug {
                        eprintln!("medha: acquired {}", lock_path.display());
                    }
                    return Ok(guard(false));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Some(seen) = inspect(&lock_path, options.grace_secs)
                    && reclaim(&lock_path, &seen)
                {
                    continue;
                }
            }
            Err(err) => {
                return Err(LockError::LockDirUnwritable {
                    lock_dir,
                    reason: err.to_string(),
                });
            }
        }
        if Instant::now() >= deadline {
            return Err(timeout_error(&lock_path, options));
        }
        nap();
    }
}

/// A process started under a parent's `medha lock run` (or the shell's): only
/// when the parent's claim is still true, so a pair inherited from a dead
/// parent cannot turn into a write without a lock.
fn inherited(lock: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> bool {
    let Some(pid) = env(ENV_LOCK_PID).and_then(|pid| pid.into_string().ok()) else {
        return false;
    };
    env(ENV_LOCK_HELD).is_some_and(|held| Path::new(&held) == lock)
        && !pid.is_empty()
        && holder_pid(lock) == pid
}
