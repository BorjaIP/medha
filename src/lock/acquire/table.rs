//! The in-process table: re-entrancy for the owning thread, a wait for the rest.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::{self, ThreadId};
use std::time::Instant;

use crate::lock::error::LockError;
use crate::lock::signal::is_interrupted;

use super::dir::{interrupt_error, timeout_error};
use super::{LockOptions, NAP};

pub(super) struct HeldEntry {
    owner: ThreadId,
    pub(super) depth: usize,
    pub(super) token: String,
}

pub(super) type Entries = Mutex<HashMap<PathBuf, HeldEntry>>;

static LOCK_TABLE: OnceLock<(Entries, Condvar)> = OnceLock::new();

pub(super) fn table() -> &'static (Entries, Condvar) {
    LOCK_TABLE.get_or_init(|| (Mutex::new(HashMap::new()), Condvar::new()))
}

pub(super) fn lock_entries(entries: &Entries) -> MutexGuard<'_, HashMap<PathBuf, HeldEntry>> {
    entries
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Sleep up to [`NAP`], or until another thread of this process releases a lock.
pub(super) fn nap() {
    let (entries, changed) = table();
    let _waited = changed.wait_timeout(lock_entries(entries), NAP);
}

pub(super) fn register(lock: &Path, token: String) {
    let (entries, _) = table();
    lock_entries(entries).insert(
        lock.to_path_buf(),
        HeldEntry {
            owner: thread::current().id(),
            depth: 1,
            token,
        },
    );
}

/// Settle the in-process question before touching the disk: a re-entrant call
/// from the owning thread succeeds at once, a call from another thread waits for
/// the owner to release. `false` means no thread of this process holds it.
pub(super) fn claim_slot(
    lock: &Path,
    options: &LockOptions,
    deadline: Instant,
) -> Result<bool, LockError> {
    let (entries, changed) = table();
    let me = thread::current().id();
    let mut held = lock_entries(entries);
    loop {
        match held.get_mut(lock) {
            None => return Ok(false),
            Some(entry) if entry.owner == me => {
                entry.depth += 1;
                return Ok(true);
            }
            Some(_) => {}
        }
        if is_interrupted() {
            return Err(interrupt_error());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            drop(held);
            return Err(timeout_error(lock, options));
        }
        held = changed
            .wait_timeout(held, remaining.min(NAP))
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .0;
    }
}
