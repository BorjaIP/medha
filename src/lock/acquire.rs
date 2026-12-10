//! Taking, holding and releasing the vault lock.
//!
//! The same lock `scripts/medha-lock.sh` and the plugin take: the directory
//! `<lock dir>/<cksum>.lock`, created with `mkdir` (atomic, and it fails when the
//! name exists on every local filesystem). `pid`, `started` and an `owner` token
//! go inside. A lock whose pid is gone and which has sat for the grace period is
//! stale and is moved aside; a running pid is never stale, however old.
//!
//! Inside one process a table keyed by lock path adds re-entrancy for the owning
//! thread and a condition variable for the others; a child started by
//! `medha lock run` is let through by a verified `MEDHA_LOCK_HELD` /
//! `MEDHA_LOCK_PID` pair.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::error::LockError;
use super::hash::{lock_file_for, resolve_lock_dir, resolve_vault_root};
use super::signal::is_interrupted;
use super::stale::{Seen, inspect};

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
const NAP: Duration = Duration::from_millis(20);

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
            // Move aside first: removing in place leaves a window where the name is
            // still taken by a directory that is half empty.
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

// --- the in-process table ----------------------------------------------------

struct HeldEntry {
    owner: ThreadId,
    depth: usize,
    token: String,
}

type Entries = Mutex<HashMap<PathBuf, HeldEntry>>;

static LOCK_TABLE: OnceLock<(Entries, Condvar)> = OnceLock::new();

fn table() -> &'static (Entries, Condvar) {
    LOCK_TABLE.get_or_init(|| (Mutex::new(HashMap::new()), Condvar::new()))
}

fn lock_entries(entries: &Entries) -> MutexGuard<'_, HashMap<PathBuf, HeldEntry>> {
    entries
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Sleep up to [`NAP`], or until another thread of this process releases a lock.
fn nap() {
    let (entries, changed) = table();
    let _waited = changed.wait_timeout(lock_entries(entries), NAP);
}

// --- configuration -----------------------------------------------------------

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

// --- public entry points -----------------------------------------------------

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

/// Run `command` while holding the vault lock of `dir`; the child inherits
/// stdio and `MEDHA_LOCK_HELD` / `MEDHA_LOCK_PID`, so a `medha` it calls does
/// not wait on its own parent. Returns the child's exit code.
///
/// # Errors
/// Lock errors, [`LockError::Io`] when the child cannot start, and
/// [`LockError::Interrupted`] when a signal arrives first (the child is killed).
pub fn run_under_lock(
    dir: &Path,
    command: &[String],
    options: &LockOptions,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<u8, LockError> {
    let (program, args) = command.split_first().ok_or_else(|| LockError::Io {
        path: dir.to_path_buf(),
        reason: "no command given".to_owned(),
    })?;
    let guard = acquire_with(dir, options, env)?;
    let mut child = Command::new(program)
        .args(args)
        .env(ENV_LOCK_HELD, guard.lock_path())
        .env(ENV_LOCK_PID, std::process::id().to_string())
        .spawn()
        .map_err(|err| LockError::Io {
            path: PathBuf::from(program),
            reason: format!("cannot run the command: {err}"),
        })?;

    loop {
        match child.try_wait() {
            Ok(Some(status)) => return exit_byte(status),
            Ok(None) => {}
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(LockError::io(program, &err));
            }
        }
        if is_interrupted() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(interrupt_error());
        }
        thread::sleep(NAP);
    }
}

/// The child's exit code; a signal `s` is `128 + s`, and a child that died of
/// SIGINT is an interrupt of ours.
fn exit_byte(status: ExitStatus) -> Result<u8, LockError> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            if signal == 2 {
                return Err(interrupt_error());
            }
            return Ok(u8::try_from(128 + signal).unwrap_or(255));
        }
    }
    Ok(status
        .code()
        .map_or(1, |code| u8::try_from(code & 0xff).unwrap_or(1)))
}

// --- helpers of the acquire loop ---------------------------------------------

fn interrupt_error() -> LockError {
    LockError::Interrupted {
        context: "waiting for or holding the vault lock".to_owned(),
    }
}

/// `started + timeout`, clamped so an absurd `--wait` cannot overflow `Instant`.
fn deadline_after(started: Instant, timeout: Duration) -> Instant {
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
fn sibling(lock: &Path, what: &str) -> PathBuf {
    let mut name = lock.as_os_str().to_owned();
    name.push(format!(".{what}.{}", new_token()));
    PathBuf::from(name)
}

fn new_token() -> String {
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
fn write_owner(lock: &Path, token: &str) -> bool {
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
fn reclaim(lock: &Path, seen: &Seen) -> bool {
    let aside = sibling(lock, "stale");
    if fs::rename(lock, &aside).is_err() {
        return false;
    }
    if Seen::stamp(&aside) != seen.stamp {
        // Not what was inspected: put it back unless the name was taken again.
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

fn register(lock: &Path, token: String) {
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
fn claim_slot(lock: &Path, options: &LockOptions, deadline: Instant) -> Result<bool, LockError> {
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

fn holder_pid(lock: &Path) -> String {
    fs::read_to_string(lock.join("pid"))
        .map(|text| text.trim().to_owned())
        .ok()
        .filter(|pid| !pid.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

fn timeout_error(lock: &Path, options: &LockOptions) -> LockError {
    LockError::Timeout {
        path: lock.to_path_buf(),
        timeout_secs: options.timeout.as_secs(),
        holder: holder_pid(lock),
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
