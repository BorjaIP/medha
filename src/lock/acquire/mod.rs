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

const DEFAULT_GRACE_SECS: u64 = 2;
pub(super) const NAP: Duration = Duration::from_millis(20);

#[derive(Debug, Clone)]
pub struct LockOptions {
    pub timeout: Duration,
    pub grace_secs: u64,
    pub debug: bool,
}

impl LockOptions {
    pub(crate) fn for_run_finish(mut self) -> Self {
        const RUN_FINISH_GRACE: Duration = Duration::from_secs(3);
        self.timeout = self.timeout.max(RUN_FINISH_GRACE);
        self
    }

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

#[derive(Debug)]
pub struct VaultLockGuard {
    lock_path: PathBuf,
    borrowed: bool,
    debug: bool,
}

impl VaultLockGuard {
    pub(crate) fn borrowed(&self) -> bool {
        self.borrowed
    }

    #[must_use]
    pub fn lock_path(&self) -> &Path {
        &self.lock_path
    }
}

impl Drop for VaultLockGuard {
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

pub fn acquire_with(
    vault: &Path,
    options: &LockOptions,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VaultLockGuard, LockError> {
    acquire(vault, options, env, false)
}

pub(crate) fn acquire(
    vault: &Path,
    options: &LockOptions,
    env: &dyn Fn(&str) -> Option<OsString>,
    finalizing: bool,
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
        if is_interrupted() && !finalizing {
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
        if finalizing && is_interrupted() {
            return Err(interrupt_error());
        }
        if Instant::now() >= deadline {
            return Err(timeout_error(&lock_path, options));
        }
        nap();
    }
}

pub(crate) fn inherited(lock: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> bool {
    let Some(pid) = env(ENV_LOCK_PID).and_then(|pid| pid.into_string().ok()) else {
        return false;
    };
    env(ENV_LOCK_HELD).is_some_and(|held| Path::new(&held) == lock)
        && !pid.is_empty()
        && holder_pid(lock) == pid
}
