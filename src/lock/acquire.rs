//! Taking, holding and releasing the vault lock.
//!
//! One exclusive lock per vault, kept in a machine-local state directory:
//!
//! * `<hash>.lock` is locked with the OS (`File::try_lock`: `flock` on Unix,
//!   `LockFileEx` on Windows). The kernel drops it when the process dies, so
//!   there is no stale lock to detect and no grace window. The file is created
//!   once and **never unlinked**: unlinking an `flock` file on release lets one
//!   process lock the old inode while another creates and locks a new one.
//! * `<hash>.holder.json` says who holds it (see `holder`).
//! * `<hash>.lock.excl` is the fallback for filesystems that reject advisory
//!   locks: an `O_CREAT | O_EXCL` sentinel, reclaimed only from a holder that
//!   is provably dead on this machine, never because it looks old.
//!
//! Inside one process a table keyed by lock path adds re-entrancy for the
//! owning thread and a condition variable for the others; a child started by
//! `medha lock run` is let through by a verified `MEDHA_LOCK_HELD` /
//! `MEDHA_LOCK_TOKEN` pair.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Write as _};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use super::error::LockError;
use super::hash::{excl_path, holder_path, lock_file_for, resolve_lock_dir, resolve_vault_root};
use super::holder::{
    HolderInfo, current_holder, describe_holder, local_boot_id, local_hostname, next_seq,
    read_holder, read_holder_file, write_holder,
};
use super::signal::interrupted;
use super::stale::{StaleVerdict, assess_stale};
use crate::clock::{self, Clock, SystemClock};

pub const DEFAULT_TIMEOUT_SECS: u64 = 10;
pub const ENV_LOCK_TIMEOUT: &str = "MEDHA_LOCK_TIMEOUT";
pub const ENV_LOCK_BACKEND: &str = "MEDHA_LOCK_BACKEND";
pub const ENV_LOCK_DEBUG: &str = "MEDHA_LOCK_DEBUG";
pub const ENV_LOCK_ALLOW_SYNCED: &str = "MEDHA_LOCK_ALLOW_SYNCED";
pub const ENV_LOCK_HELD: &str = "MEDHA_LOCK_HELD";
pub const ENV_LOCK_TOKEN: &str = "MEDHA_LOCK_TOKEN";

/// Longest nap between attempts, and so the longest an interrupt waits to be seen.
const MAX_NAP: Duration = Duration::from_millis(50);
/// How often `run_under_lock` looks at its child and at the interrupt flag.
const CHILD_POLL: Duration = Duration::from_millis(20);
/// Longest `cmd` kept in the holder record.
const MAX_CMD_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LockBackend {
    /// Advisory file lock, falling back to `Excl` when the filesystem refuses it.
    #[default]
    Auto,
    /// Advisory file lock only; refusal is an error.
    Advisory,
    /// `O_CREAT | O_EXCL` sentinel only.
    Excl,
}

#[derive(Debug, Clone)]
pub struct LockOptions {
    pub timeout: Duration,
    /// Overrides `MEDHA_LOCK_DIR` and the state directory.
    pub lock_dir: Option<PathBuf>,
    pub backend: LockBackend,
    /// What to show as the holder's command in a timeout message.
    pub cmd: String,
    /// `MEDHA_LOCK_ALLOW_SYNCED=1`: warn instead of refusing a Syncthing folder.
    pub allow_synced: bool,
    /// `MEDHA_LOCK_DEBUG=1`: print acquire and release lines.
    pub debug: bool,
    /// An extra interrupt flag, checked alongside the process-wide one.
    pub interrupt: Option<Arc<AtomicBool>>,
}

impl LockOptions {
    /// Options from the environment and an optional `--wait` value.
    ///
    /// # Errors
    /// [`LockError::InvalidTimeout`] or [`LockError::InvalidBackend`].
    pub fn from_env(
        env: &dyn Fn(&str) -> Option<OsString>,
        wait: Option<&str>,
        cmd: &str,
    ) -> Result<Self, LockError> {
        let flag = |name: &str| env(name).is_some_and(|value| value == OsStr::new("1"));
        Ok(Self {
            timeout: resolve_timeout(wait, env)?,
            lock_dir: None,
            backend: resolve_backend(env)?,
            cmd: cmd.chars().take(MAX_CMD_CHARS).collect(),
            allow_synced: flag(ENV_LOCK_ALLOW_SYNCED),
            debug: flag(ENV_LOCK_DEBUG),
            interrupt: None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockStatus {
    Free {
        lock_path: PathBuf,
        last_holder: Option<HolderInfo>,
    },
    Held {
        lock_path: PathBuf,
        holder: Option<HolderInfo>,
        verdict: StaleVerdict,
    },
}

/// An active per-vault exclusive lock. Not `Clone`: dropping it is the release.
#[derive(Debug)]
pub struct VaultLockGuard {
    lock_path: PathBuf,
    vault_root: PathBuf,
    backend: LockBackend,
    holder: HolderInfo,
    /// Inherited from a parent `medha lock run`; dropping releases nothing.
    borrowed: bool,
    debug: bool,
}

impl VaultLockGuard {
    #[must_use]
    pub fn lock_path(&self) -> &Path {
        &self.lock_path
    }

    #[must_use]
    pub fn vault_root(&self) -> &Path {
        &self.vault_root
    }

    /// The backend in use: `Advisory` or `Excl`, never `Auto`.
    #[must_use]
    pub fn backend(&self) -> LockBackend {
        self.backend
    }

    #[must_use]
    pub fn holder(&self) -> &HolderInfo {
        &self.holder
    }

    #[must_use]
    pub fn is_borrowed(&self) -> bool {
        self.borrowed
    }
}

impl Drop for VaultLockGuard {
    /// Never panics and never unlinks `<hash>.lock`.
    fn drop(&mut self) {
        if self.borrowed {
            return;
        }
        let (entries, changed) = table();
        let released = {
            let mut entries = lock_entries(entries);
            match entries.get_mut(&self.lock_path) {
                Some(entry) => {
                    entry.depth = entry.depth.saturating_sub(1);
                    if entry.depth > 0 {
                        return;
                    }
                }
                None => return,
            }
            entries.remove(&self.lock_path)
        };
        if let Some(entry) = released {
            match entry.resource {
                HeldResource::Advisory(file) => {
                    let _ = file.unlock();
                    drop(file);
                }
                HeldResource::Excl { excl_path, token } => {
                    if read_holder_file(&excl_path).is_some_and(|found| found.token == token) {
                        let _ = fs::remove_file(&excl_path);
                    }
                }
            }
        }
        changed.notify_all();
        if self.debug {
            eprintln!("medha: released {}", self.lock_path.display());
        }
    }
}

// --- the in-process table ----------------------------------------------------

enum HeldResource {
    Advisory(File),
    Excl { excl_path: PathBuf, token: String },
}

struct HeldEntry {
    owner: ThreadId,
    depth: usize,
    resource: HeldResource,
    holder: HolderInfo,
}

impl HeldEntry {
    fn backend(&self) -> LockBackend {
        match self.resource {
            HeldResource::Advisory(_) => LockBackend::Advisory,
            HeldResource::Excl { .. } => LockBackend::Excl,
        }
    }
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

/// Sleep up to `nap`, or until another thread of this process releases a lock.
fn nap(nap: Duration) {
    let (entries, changed) = table();
    let held = lock_entries(entries);
    let _waited = changed.wait_timeout(held, nap);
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
    if let Some(text) = flag {
        return parse_seconds(text).map(Duration::from_secs).ok_or_else(|| {
            LockError::InvalidTimeout {
                origin: "--wait",
                value: text.to_owned(),
            }
        });
    }
    match env(ENV_LOCK_TIMEOUT).filter(|value| !value.is_empty()) {
        None => Ok(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
        Some(value) => match value.into_string() {
            Ok(text) => {
                parse_seconds(&text)
                    .map(Duration::from_secs)
                    .ok_or(LockError::InvalidTimeout {
                        origin: ENV_LOCK_TIMEOUT,
                        value: text,
                    })
            }
            Err(raw) => Err(LockError::InvalidTimeout {
                origin: ENV_LOCK_TIMEOUT,
                value: raw.to_string_lossy().into_owned(),
            }),
        },
    }
}

/// `MEDHA_LOCK_BACKEND`: `auto` (default), `advisory` or `excl`.
///
/// # Errors
/// [`LockError::InvalidBackend`] for any other value.
pub fn resolve_backend(env: &dyn Fn(&str) -> Option<OsString>) -> Result<LockBackend, LockError> {
    let Some(value) = env(ENV_LOCK_BACKEND).filter(|value| !value.is_empty()) else {
        return Ok(LockBackend::Auto);
    };
    match value.to_str() {
        Some("auto") => Ok(LockBackend::Auto),
        Some("advisory") => Ok(LockBackend::Advisory),
        Some("excl") => Ok(LockBackend::Excl),
        _ => Err(LockError::InvalidBackend {
            value: value.to_string_lossy().into_owned(),
        }),
    }
}

// --- public entry points -----------------------------------------------------

/// Take the lock of the vault that owns `vault`, with the environment's settings.
///
/// # Errors
/// Any [`LockError`].
pub fn acquire(vault: &Path) -> Result<VaultLockGuard, LockError> {
    let env = |name: &str| std::env::var_os(name);
    let options = LockOptions::from_env(&env, None, "medha")?;
    acquire_with(vault, &options, &SystemClock, &env)
}

/// Take the vault lock, waiting up to `options.timeout`.
///
/// # Errors
/// [`LockError::Timeout`] when it stays contended, [`LockError::Interrupted`]
/// on a signal, and the configuration and I/O variants otherwise.
pub fn acquire_with(
    vault: &Path,
    options: &LockOptions,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VaultLockGuard, LockError> {
    let root = resolve_vault_root(vault)?;
    let lock_dir = resolve_lock_dir(options.lock_dir.as_deref(), env)?;
    let lock_path = lock_file_for(&root, &lock_dir);

    if let Some(guard) = inherited_guard(&root, &lock_path, options, env) {
        return Ok(guard);
    }

    let flag = options.interrupt.as_deref();
    let started = Instant::now();
    let deadline = deadline_after(started, options.timeout);
    let holder = current_holder(
        &options.cmd,
        clock.now().format(clock::FORMAT).to_string(),
        &root,
    );
    let mut backend = match options.backend {
        LockBackend::Excl => LockBackend::Excl,
        LockBackend::Auto | LockBackend::Advisory => LockBackend::Advisory,
    };
    let mut file: Option<File> = None;
    let mut prepared = false;
    let mut attempt = 0_usize;

    loop {
        if interrupted(flag) {
            return Err(interrupt_error());
        }
        if let Some(guard) = claim_slot(&lock_path, &root, options, deadline)? {
            return Ok(guard);
        }
        if !prepared {
            prepare_lock_dir(&lock_dir, &root, options)?;
            let opened = open_lock_file(&lock_path, &lock_dir)?;
            // The sentinel backend only needs the lock file to exist.
            file = (backend == LockBackend::Advisory).then_some(opened);
            prepared = true;
        }

        let outcome = match (backend, file.as_ref()) {
            (LockBackend::Advisory, Some(open)) => {
                try_advisory(open, &lock_path, &lock_dir, options, &holder)?
            }
            _ => try_excl(&lock_path, &lock_dir, &holder)?,
        };
        match outcome {
            Attempt::Acquired => {
                let resource = match (backend, file.take()) {
                    (LockBackend::Advisory, Some(open)) => HeldResource::Advisory(open),
                    _ => HeldResource::Excl {
                        excl_path: excl_path(&lock_path),
                        token: holder.token.clone(),
                    },
                };
                return Ok(register(&lock_path, &root, resource, holder, options));
            }
            Attempt::Retry => continue,
            Attempt::FallBack => {
                backend = LockBackend::Excl;
                file = None;
                continue;
            }
            Attempt::Contended => {}
        }

        if Instant::now() >= deadline {
            return Err(timeout_error(&lock_path, options, None));
        }
        nap(next_nap(attempt, started).min(deadline.saturating_duration_since(Instant::now())));
        attempt += 1;
    }
}

/// Who holds the lock of `vault`, without taking it.
///
/// Opens the lock file read-only and probes it, so a free lock is reported
/// free and a held one carries the sidecar's record and a stale verdict.
///
/// # Errors
/// Path and configuration errors; a probe that fails is reported as free.
pub fn inspect(
    vault: &Path,
    lock_dir: Option<&Path>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<LockStatus, LockError> {
    let root = resolve_vault_root(vault)?;
    let dir = resolve_lock_dir(lock_dir, env)?;
    let lock_path = lock_file_for(&root, &dir);
    let local_host = local_hostname();
    let local_boot = local_boot_id();

    let excl = excl_path(&lock_path);
    if excl.exists() {
        let holder = read_holder_file(&excl);
        let verdict = assess_stale(holder.as_ref(), &excl, &local_host, local_boot.as_deref());
        return Ok(LockStatus::Held {
            lock_path,
            holder,
            verdict,
        });
    }

    let free = |lock_path: PathBuf| LockStatus::Free {
        last_holder: read_holder_file(&holder_path(&lock_path)),
        lock_path,
    };
    let Ok(file) = OpenOptions::new().read(true).open(&lock_path) else {
        return Ok(free(lock_path));
    };
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => {
            let holder = read_holder(&lock_path);
            let sentinel = holder_path(&lock_path);
            let verdict = assess_stale(
                holder.as_ref(),
                &sentinel,
                &local_host,
                local_boot.as_deref(),
            );
            Ok(LockStatus::Held {
                lock_path,
                holder,
                verdict,
            })
        }
        Ok(()) => {
            let _ = file.unlock();
            Ok(free(lock_path))
        }
        Err(TryLockError::Error(_)) => Ok(free(lock_path)),
    }
}

/// Run `command` while holding the vault lock of `dir`; the child inherits
/// stdio and `MEDHA_LOCK_HELD` / `MEDHA_LOCK_TOKEN`, so a `medha` it calls
/// does not wait on its own parent. Returns the child's exit code.
///
/// # Errors
/// Lock errors, [`LockError::Io`] when the child cannot start, and
/// [`LockError::Interrupted`] when a signal arrives first (the child is killed).
pub fn run_under_lock(
    dir: &Path,
    command: &[String],
    options: &LockOptions,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<u8, LockError> {
    let (program, args) = command.split_first().ok_or_else(|| LockError::Io {
        path: dir.to_path_buf(),
        reason: "no command given".to_owned(),
    })?;
    let guard = acquire_with(dir, options, clock, env)?;
    let mut child = Command::new(program)
        .args(args)
        .env(ENV_LOCK_HELD, guard.lock_path())
        .env(ENV_LOCK_TOKEN, &guard.holder().token)
        .spawn()
        .map_err(|err| LockError::Io {
            path: PathBuf::from(program),
            reason: format!("cannot run the command: {err}"),
        })?;

    let flag = options.interrupt.as_deref();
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
        if interrupted(flag) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(LockError::Interrupted {
                context: "running the command under the vault lock".to_owned(),
            });
        }
        thread::sleep(CHILD_POLL);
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
                return Err(LockError::Interrupted {
                    context: "running the command under the vault lock".to_owned(),
                });
            }
            return Ok(u8::try_from(128 + signal).unwrap_or(255));
        }
    }
    Ok(status
        .code()
        .map_or(1, |code| u8::try_from(code & 0xff).unwrap_or(1)))
}

// --- helpers of the acquire loop ---------------------------------------------

enum Attempt {
    Acquired,
    Contended,
    /// A stale sentinel was reclaimed: try again at once.
    Retry,
    /// The filesystem refuses advisory locks: switch to the sentinel.
    FallBack,
}

fn interrupt_error() -> LockError {
    LockError::Interrupted {
        context: "waiting for the vault lock".to_owned(),
    }
}

/// `started + timeout`, clamped so an absurd `--wait` cannot overflow `Instant`.
fn deadline_after(started: Instant, timeout: Duration) -> Instant {
    const TEN_YEARS: Duration = Duration::from_secs(10 * 365 * 24 * 3600);
    started
        .checked_add(timeout)
        .unwrap_or_else(|| started + TEN_YEARS)
}

/// 5, 10, 20, 40, then 50 ms, each with up to 20% of deterministic jitter, and
/// never more than [`MAX_NAP`] so an interrupt is seen promptly.
fn next_nap(attempt: usize, since: Instant) -> Duration {
    const BASE_MS: [u64; 5] = [5, 10, 20, 40, 50];
    let base_ms = BASE_MS[attempt.min(BASE_MS.len() - 1)];
    let mut x = (u64::from(std::process::id()) << 32)
        ^ (attempt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ u64::from(since.elapsed().subsec_nanos());
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    let factor_pct = 80 + (x % 41);
    Duration::from_millis((base_ms * factor_pct / 100).max(1)).min(MAX_NAP)
}

/// Settle the in-process question before touching the OS: a re-entrant call
/// from the owning thread returns a guard at once, a call from another thread
/// waits for the owner to release. `None` means no thread of this process holds it.
fn claim_slot(
    lock_path: &Path,
    root: &Path,
    options: &LockOptions,
    deadline: Instant,
) -> Result<Option<VaultLockGuard>, LockError> {
    enum Seen {
        Free,
        Mine(HolderInfo, LockBackend),
        Theirs(HolderInfo),
    }
    let (entries, changed) = table();
    let me = thread::current().id();
    let flag = options.interrupt.as_deref();
    let mut held = lock_entries(entries);
    loop {
        let seen = match held.get_mut(lock_path) {
            None => Seen::Free,
            Some(entry) if entry.owner == me => {
                entry.depth += 1;
                Seen::Mine(entry.holder.clone(), entry.backend())
            }
            Some(entry) => Seen::Theirs(entry.holder.clone()),
        };
        match seen {
            Seen::Free => return Ok(None),
            Seen::Mine(holder, backend) => {
                return Ok(Some(VaultLockGuard {
                    lock_path: lock_path.to_path_buf(),
                    vault_root: root.to_path_buf(),
                    backend,
                    holder,
                    borrowed: false,
                    debug: options.debug,
                }));
            }
            Seen::Theirs(holder) => {
                if interrupted(flag) {
                    return Err(interrupt_error());
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    drop(held);
                    return Err(timeout_error(lock_path, options, Some(holder)));
                }
                held = changed
                    .wait_timeout(held, remaining.min(MAX_NAP))
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .0;
            }
        }
    }
}

fn register(
    lock_path: &Path,
    root: &Path,
    resource: HeldResource,
    holder: HolderInfo,
    options: &LockOptions,
) -> VaultLockGuard {
    let backend = match resource {
        HeldResource::Advisory(_) => LockBackend::Advisory,
        HeldResource::Excl { .. } => LockBackend::Excl,
    };
    let (entries, _) = table();
    lock_entries(entries).insert(
        lock_path.to_path_buf(),
        HeldEntry {
            owner: thread::current().id(),
            depth: 1,
            resource,
            holder: holder.clone(),
        },
    );
    if options.debug {
        eprintln!("medha: acquired {}", lock_path.display());
    }
    VaultLockGuard {
        lock_path: lock_path.to_path_buf(),
        vault_root: root.to_path_buf(),
        backend,
        holder,
        borrowed: false,
        debug: options.debug,
    }
}

fn timeout_error(
    lock_path: &Path,
    options: &LockOptions,
    in_process: Option<HolderInfo>,
) -> LockError {
    let holder = in_process.or_else(|| read_holder(lock_path));
    LockError::Timeout {
        path: lock_path.to_path_buf(),
        timeout_secs: options.timeout.as_secs(),
        holder_summary: describe_holder(lock_path, holder.as_ref()),
    }
}

/// One non-blocking try on the OS lock.
fn try_advisory(
    file: &File,
    lock_path: &Path,
    lock_dir: &Path,
    options: &LockOptions,
    holder: &HolderInfo,
) -> Result<Attempt, LockError> {
    match file.try_lock() {
        Ok(()) => {
            if let Err(err) = write_holder(lock_path, holder) {
                let _ = file.unlock();
                return Err(LockError::io(holder_path(lock_path), &err));
            }
            Ok(Attempt::Acquired)
        }
        Err(TryLockError::WouldBlock) => Ok(Attempt::Contended),
        Err(TryLockError::Error(err)) if is_lock_unsupported(&err) => {
            if options.backend == LockBackend::Advisory {
                return Err(LockError::AdvisoryUnsupported {
                    path: lock_path.to_path_buf(),
                    reason: err.to_string(),
                });
            }
            eprintln!(
                "medha: warning: advisory file locks unsupported on {} ({err}); falling back to atomic excl lock",
                lock_dir.display()
            );
            Ok(Attempt::FallBack)
        }
        Err(TryLockError::Error(err)) => Err(LockError::io(lock_path, &err)),
    }
}

/// One try on the `O_CREAT | O_EXCL` sentinel, reclaiming it first when its
/// holder is provably dead.
fn try_excl(lock_path: &Path, lock_dir: &Path, holder: &HolderInfo) -> Result<Attempt, LockError> {
    let excl = excl_path(lock_path);
    match OpenOptions::new().write(true).create_new(true).open(&excl) {
        Ok(mut file) => {
            let mut json = serde_json::to_vec(holder).map_err(|err| LockError::Io {
                path: excl.clone(),
                reason: err.to_string(),
            })?;
            json.push(b'\n');
            if let Err(err) = file.write_all(&json).and_then(|()| file.flush()) {
                drop(file);
                let _ = fs::remove_file(&excl);
                return Err(LockError::io(&excl, &err));
            }
            Ok(Attempt::Acquired)
        }
        Err(err) if err.kind() == ErrorKind::AlreadyExists => {
            let found = read_holder_file(&excl);
            let verdict = assess_stale(
                found.as_ref(),
                &excl,
                &local_hostname(),
                local_boot_id().as_deref(),
            );
            match (verdict, found) {
                (StaleVerdict::ProvablyDead { reason }, Some(inspected))
                    if reclaim_excl(&excl, &inspected, &reason) =>
                {
                    Ok(Attempt::Retry)
                }
                _ => Ok(Attempt::Contended),
            }
        }
        Err(err) => Err(open_error(&excl, lock_dir, &err)),
    }
}

/// Move a dead holder's sentinel aside and delete it, but only the record that
/// was inspected: if the name changed hands in between, put the newcomer back.
fn reclaim_excl(excl: &Path, inspected: &HolderInfo, reason: &str) -> bool {
    if !read_holder_file(excl).is_some_and(|current| current.token == inspected.token) {
        return false;
    }
    let name = excl
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let aside = excl.with_file_name(format!(
        "{name}.stale.{}.{}",
        std::process::id(),
        next_seq()
    ));
    if fs::rename(excl, &aside).is_err() {
        return false;
    }
    let moved_the_inspected =
        read_holder_file(&aside).is_some_and(|moved| moved.token == inspected.token);
    if !moved_the_inspected {
        // `hard_link` fails when the name is taken, so this never overwrites.
        let _ = fs::hard_link(&aside, excl);
        let _ = fs::remove_file(&aside);
        return false;
    }
    let _ = fs::remove_file(&aside);
    eprintln!(
        "medha: reclaimed stale excl lock {} ({reason})",
        excl.display()
    );
    true
}

/// Whether an error from `File::try_lock` means "this filesystem has no locks".
fn is_lock_unsupported(err: &io::Error) -> bool {
    if err.kind() == ErrorKind::Unsupported {
        return true;
    }
    // ENOLCK, ENOSYS, EOPNOTSUPP.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const UNSUPPORTED: [i32; 3] = [37, 38, 95];
    #[cfg(all(unix, not(any(target_os = "linux", target_os = "android"))))]
    const UNSUPPORTED: [i32; 3] = [77, 78, 45];
    #[cfg(unix)]
    return err
        .raw_os_error()
        .is_some_and(|code| UNSUPPORTED.contains(&code));
    #[cfg(not(unix))]
    false
}

fn open_error(path: &Path, lock_dir: &Path, err: &io::Error) -> LockError {
    match err.kind() {
        ErrorKind::PermissionDenied
        | ErrorKind::ReadOnlyFilesystem
        | ErrorKind::IsADirectory
        | ErrorKind::NotADirectory => LockError::LockDirUnwritable {
            lock_dir: lock_dir.to_path_buf(),
            reason: err.to_string(),
        },
        _ => LockError::io(path, err),
    }
}

fn open_lock_file(lock_path: &Path, lock_dir: &Path) -> Result<File, LockError> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)
        .map_err(|err| open_error(lock_path, lock_dir, &err))
}

// --- a child of `medha lock run` ----------------------------------------------

/// A guard for a process started under a parent's `medha lock run`, but only
/// when the parent's claim is still true: the token on disk matches and the lock
/// is verifiably held. A stale pair inherited from a dead parent fails here.
fn inherited_guard(
    root: &Path,
    lock_path: &Path,
    options: &LockOptions,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Option<VaultLockGuard> {
    let held = env(ENV_LOCK_HELD)?;
    let token = env(ENV_LOCK_TOKEN)?.into_string().ok()?;
    if token.is_empty() || Path::new(&held) != lock_path {
        return None;
    }
    let (holder, backend) = verified_holder(lock_path, &token)?;
    Some(VaultLockGuard {
        lock_path: lock_path.to_path_buf(),
        vault_root: root.to_path_buf(),
        backend,
        holder,
        borrowed: true,
        debug: options.debug,
    })
}

fn verified_holder(lock_path: &Path, token: &str) -> Option<(HolderInfo, LockBackend)> {
    let excl = excl_path(lock_path);
    if let Some(found) = read_holder_file(&excl).filter(|found| found.token == token) {
        let verdict = assess_stale(
            Some(&found),
            &excl,
            &local_hostname(),
            local_boot_id().as_deref(),
        );
        if !matches!(verdict, StaleVerdict::ProvablyDead { .. }) {
            return Some((found, LockBackend::Excl));
        }
    }
    let found = read_holder_file(&holder_path(lock_path)).filter(|found| found.token == token)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock_path)
        .ok()?;
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => Some((found, LockBackend::Advisory)),
        Ok(()) => {
            // Free after all: the parent is gone and the pair is stale.
            let _ = file.unlock();
            None
        }
        Err(TryLockError::Error(_)) => None,
    }
}

// --- the lock directory --------------------------------------------------------

fn prepare_lock_dir(lock_dir: &Path, root: &Path, options: &LockOptions) -> Result<(), LockError> {
    let resolved = normalize_target_dir(lock_dir);
    refuse_synced(&resolved, lock_dir, root, options.allow_synced)?;
    fs::create_dir_all(lock_dir).map_err(|err| LockError::LockDirUnwritable {
        lock_dir: lock_dir.to_path_buf(),
        reason: err.to_string(),
    })
}

/// `dir` made absolute, with its deepest existing ancestor canonicalised (so
/// symlinks cannot hide a vault or a synced folder) and the rest appended.
fn normalize_target_dir(dir: &Path) -> PathBuf {
    let absolute = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir().map_or_else(|_| dir.to_path_buf(), |cwd| cwd.join(dir))
    };
    let mut base = absolute.clone();
    let mut tail: Vec<OsString> = Vec::new();
    let mut resolved = loop {
        if let Ok(canonical) = fs::canonicalize(&base) {
            break canonical;
        }
        match base.components().next_back() {
            Some(last @ (Component::Normal(_) | Component::ParentDir)) => {
                tail.push(last.as_os_str().to_owned());
                base.pop();
            }
            _ => break absolute,
        }
    };
    for part in tail.iter().rev() {
        if part == OsStr::new("..") {
            resolved.pop();
        } else {
            resolved.push(part);
        }
    }
    resolved
}

const CLOUD_EXACT: [&str; 4] = ["dropbox", "onedrive", "google drive", "icloud drive"];

fn refuse_synced(
    resolved: &Path,
    lock_dir: &Path,
    root: &Path,
    allow_synced: bool,
) -> Result<(), LockError> {
    let refuse = |reason: String| LockError::LockDirInSyncedFolder {
        lock_dir: lock_dir.to_path_buf(),
        reason,
    };
    // Rule A: never inside the vault, which Syncthing replicates.
    if resolved.starts_with(root) {
        return Err(refuse(format!("inside vault {}", root.display())));
    }
    // Rule B: a Syncthing folder marker on the way up.
    let marker = |ancestor: &Path, name: &str| ancestor.join(name).symlink_metadata().is_ok();
    if let Some(ancestor) = resolved.ancestors().find(|path| marker(path, ".stfolder")) {
        if !allow_synced {
            return Err(refuse(format!(
                "inside Syncthing folder ({}/.stfolder)",
                ancestor.display()
            )));
        }
        eprintln!(
            "medha: warning: lock directory {} is inside a Syncthing folder ({}/.stfolder); proceeding because {ENV_LOCK_ALLOW_SYNCED}=1",
            lock_dir.display(),
            ancestor.display()
        );
    }
    // Rule C: a cloud-sync folder by its name; worth a warning, not a refusal.
    let by_name = resolved.components().any(|part| {
        let name = part.as_os_str().to_string_lossy().to_lowercase();
        CLOUD_EXACT.contains(&name.as_str()) || name.starts_with("onedrive - ")
    });
    if by_name || resolved.ancestors().any(|path| marker(path, ".dropbox")) {
        eprintln!(
            "medha: warning: lock directory {} appears to be inside a cloud-synced folder; keep MEDHA_LOCK_DIR machine-local",
            lock_dir.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_env(_: &str) -> Option<OsString> {
        None
    }

    #[test]
    fn timeout_precedence_and_validation() {
        assert_eq!(
            resolve_timeout(None, &no_env).ok(),
            Some(Duration::from_secs(10))
        );
        let bad = |name: &str| (name == ENV_LOCK_TIMEOUT).then(|| OsString::from("lots"));
        assert!(matches!(
            resolve_timeout(None, &bad),
            Err(LockError::InvalidTimeout { .. })
        ));
        // A valid flag wins and the bad variable is never read.
        assert_eq!(resolve_timeout(Some("0"), &bad).ok(), Some(Duration::ZERO));
        for text in ["", "-1", "+1", " 1", "1 ", "nope", "1.5"] {
            assert!(
                resolve_timeout(Some(text), &no_env).is_err(),
                "{text:?} must be rejected"
            );
        }
        let empty = |name: &str| (name == ENV_LOCK_TIMEOUT).then(OsString::new);
        assert_eq!(
            resolve_timeout(None, &empty).ok(),
            Some(Duration::from_secs(10))
        );
    }

    #[test]
    fn backend_values() {
        let with = |value: &'static str| {
            move |name: &str| (name == ENV_LOCK_BACKEND).then(|| OsString::from(value))
        };
        assert_eq!(resolve_backend(&no_env).ok(), Some(LockBackend::Auto));
        assert_eq!(resolve_backend(&with("excl")).ok(), Some(LockBackend::Excl));
        assert_eq!(
            resolve_backend(&with("advisory")).ok(),
            Some(LockBackend::Advisory)
        );
        assert!(resolve_backend(&with("bogus")).is_err());
    }

    #[test]
    fn unsupported_errors_are_recognised() {
        assert!(is_lock_unsupported(&io::Error::from(
            ErrorKind::Unsupported
        )));
        assert!(!is_lock_unsupported(&io::Error::from(
            ErrorKind::PermissionDenied
        )));
        #[cfg(target_os = "linux")]
        for code in [37, 38, 95] {
            assert!(is_lock_unsupported(&io::Error::from_raw_os_error(code)));
        }
    }

    #[test]
    fn naps_stay_within_the_schedule() {
        let since = Instant::now();
        for attempt in 0..12 {
            let nap = next_nap(attempt, since);
            assert!(nap >= Duration::from_millis(1) && nap <= MAX_NAP);
        }
    }
}
