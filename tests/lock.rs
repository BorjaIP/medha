//! The vault lock: real processes, real threads, real signals.
//!
//! Tests that need a long-lived holder or a signal drive `sh`, so they are
//! Unix-only; the rest run everywhere.

use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use medha::clock::{FixedClock, parse_stamp};
use medha::error::MedhaError;
use medha::lock::{
    HolderInfo, LockBackend, LockError, LockOptions, StaleVerdict, acquire_with, assess_stale,
    excl_path, holder_path, local_boot_id, local_hostname, lock_path, sha256_hex_32,
};

type TestResult = Result<(), Box<dyn Error>>;

const BIN: &str = env!("CARGO_BIN_EXE_medha");
const ANCIENT: &str = "2020-01-01 00:00";
const ANCIENT_EPOCH: u64 = 1_577_836_800;

// --- scaffolding -----------------------------------------------------------

/// A unique scratch directory, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Result<Self, Box<dyn Error>> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let raw =
            std::env::temp_dir().join(format!("medha-lock-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&raw)?;
        Ok(Self(fs::canonicalize(raw)?))
    }

    fn path(&self) -> &Path {
        &self.0
    }

    /// A new directory called `name` inside the scratch directory.
    fn dir(&self, name: &str) -> Result<PathBuf, Box<dyn Error>> {
        let dir = self.0.join(name);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Kills and reaps a child when the test ends, however it ends.
struct Reaper(Child);

impl Drop for Reaper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn no_env(_: &str) -> Option<OsString> {
    None
}

fn clock() -> Result<FixedClock, Box<dyn Error>> {
    Ok(FixedClock(parse_stamp("2026-12-09 14:05", "test")?))
}

/// The binary with every lock variable cleared, so the host never leaks in.
fn medha(locks: &Path) -> Command {
    let mut cmd = Command::new(BIN);
    for var in [
        "MEDHA_LOCK_TIMEOUT",
        "MEDHA_LOCK_BACKEND",
        "MEDHA_LOCK_DEBUG",
        "MEDHA_LOCK_ALLOW_SYNCED",
        "MEDHA_LOCK_HELD",
        "MEDHA_LOCK_TOKEN",
        "MDN_NOW",
    ] {
        cmd.env_remove(var);
    }
    cmd.env("MEDHA_LOCK_DIR", locks).stdin(Stdio::null());
    cmd
}

fn code(out: &Output) -> Result<i32, Box<dyn Error>> {
    out.status
        .code()
        .ok_or_else(|| "terminated by a signal".into())
}

fn text(bytes: &[u8]) -> Result<&str, Box<dyn Error>> {
    Ok(std::str::from_utf8(bytes)?)
}

fn opts(locks: &Path, backend: LockBackend, wait: Duration) -> LockOptions {
    LockOptions {
        timeout: wait,
        lock_dir: Some(locks.to_path_buf()),
        backend,
        cmd: "lock-test".to_owned(),
        allow_synced: false,
        debug: false,
        interrupt: None,
    }
}

fn wait_for(path: &Path) -> TestResult {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !path.exists() {
        if Instant::now() > deadline {
            return Err(format!("{} never appeared", path.display()).into());
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// A process that exited a moment ago: its pid is not running.
fn dead_pid() -> Result<u32, Box<dyn Error>> {
    let mut child = Command::new(BIN)
        .arg("--version")
        .stdout(Stdio::null())
        .spawn()?;
    let pid = child.id();
    child.wait()?;
    Ok(pid)
}

fn holder_record(pid: u32, hostname: &str, boot_id: Option<String>, token: &str) -> HolderInfo {
    HolderInfo {
        pid,
        hostname: hostname.to_owned(),
        boot_id,
        cmd: "planted by the test".to_owned(),
        started_at: ANCIENT.to_owned(),
        started_epoch: ANCIENT_EPOCH,
        vault: "/nowhere".to_owned(),
        token: token.to_owned(),
    }
}

fn plant(path: &Path, holder: &HolderInfo) -> TestResult {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec(holder)?)?;
    Ok(())
}

/// A project directory that is its own vault, and a lock directory beside it.
fn plain_project(scratch: &Scratch) -> Result<(PathBuf, PathBuf), Box<dyn Error>> {
    Ok((scratch.dir("proj")?, scratch.path().join("locks")))
}

/// `sh` script that marks itself ready, then holds until the marker is removed.
#[cfg(unix)]
const HOLD: &str = r#"touch "$1"; while [ -e "$1" ]; do sleep 0.05; done"#;

/// `medha lock run <proj> -- sh -c HOLD _ <marker>`, spawned and ready.
#[cfg(unix)]
fn spawn_holder(
    locks: &Path,
    proj: &Path,
    marker: &Path,
    configure: impl FnOnce(&mut Command),
) -> Result<Reaper, Box<dyn Error>> {
    let mut cmd = medha(locks);
    configure(&mut cmd);
    let child = cmd
        .args(["lock", "run"])
        .arg(proj)
        .args(["--", "sh", "-c", HOLD, "_"])
        .arg(marker)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let holder = Reaper(child);
    wait_for(marker)?;
    Ok(holder)
}

// --- 1 ---------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn two_processes_contend_without_interleaving() -> TestResult {
    let scratch = Scratch::new("contend")?;
    let (proj, locks) = plain_project(&scratch)?;
    let file = proj.join("project.md");
    let script = r#"for n in 1 2 3; do printf '%s-%s\n' "$2" "$n" >> "$1"; sleep 0.15; done"#;

    let spawn = |tag: &str| -> Result<Child, Box<dyn Error>> {
        Ok(medha(&locks)
            .args(["lock", "run"])
            .arg(&proj)
            .args(["--wait", "30", "--", "sh", "-c", script, "_"])
            .arg(&file)
            .arg(tag)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?)
    };
    let mut first = spawn("a")?;
    let mut second = spawn("b")?;
    assert!(first.wait()?.success());
    assert!(second.wait()?.success());

    let body = fs::read_to_string(&file)?;
    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(lines.len(), 6, "{lines:?}");
    let one = ["a-1", "a-2", "a-3"];
    let two = ["b-1", "b-2", "b-3"];
    assert!(
        lines[..3] == one && lines[3..] == two || lines[..3] == two && lines[3..] == one,
        "blocks interleaved: {lines:?}"
    );

    let lock = lock_path(&proj, Some(&locks), &no_env)?;
    assert!(lock.exists(), "the lock file must survive its holders");
    Ok(())
}

// --- 2 ---------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn held_lock_times_out_exit_3_with_holder_line() -> TestResult {
    let scratch = Scratch::new("timeout")?;
    let (proj, locks) = plain_project(&scratch)?;
    let marker = scratch.path().join("ready");
    let holder = spawn_holder(&locks, &proj, &marker, |_| {})?;
    let lock = lock_path(&proj, Some(&locks), &no_env)?;

    let started = Instant::now();
    let out = medha(&locks)
        .args(["lock", "run"])
        .arg(&proj)
        .args(["--wait", "1", "--", "true"])
        .output()?;
    let elapsed = started.elapsed();
    assert_eq!(code(&out)?, 3);
    assert!(
        elapsed >= Duration::from_millis(800) && elapsed <= Duration::from_secs(4),
        "{elapsed:?}"
    );
    assert!(out.stdout.is_empty());
    let stderr = text(&out.stderr)?;
    for needle in [
        "lock timed out",
        lock.to_str().ok_or("lock path is not UTF-8")?,
        &format!("pid {}", holder.0.id()),
        &local_hostname(),
        "medha lock run",
    ] {
        assert!(
            stderr.contains(needle),
            "{needle:?} missing from {stderr:?}"
        );
    }

    // The same through the environment and the JSON envelope.
    let out = medha(&locks)
        .env("MEDHA_LOCK_TIMEOUT", "1")
        .arg("--json")
        .args(["lock", "run"])
        .arg(&proj)
        .args(["--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 3);
    assert!(out.stdout.is_empty());
    let envelope: serde_json::Value = serde_json::from_str(text(&out.stderr)?.trim_end())?;
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["code"], 3);
    assert_eq!(envelope["error"], "conflict");
    Ok(())
}

// --- 3 ---------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn kill9_while_holding_releases_immediately() -> TestResult {
    let scratch = Scratch::new("kill9")?;
    let (proj, locks) = plain_project(&scratch)?;
    let marker = scratch.path().join("ready");
    let mut holder = spawn_holder(&locks, &proj, &marker, |_| {})?;
    holder.0.kill()?;
    let _ = holder.0.wait();

    let started = Instant::now();
    let guard = acquire_with(
        &proj,
        &opts(&locks, LockBackend::Auto, Duration::from_secs(1)),
        &clock()?,
        &no_env,
    )?;
    assert!(started.elapsed() < Duration::from_millis(500));
    assert_eq!(guard.backend(), LockBackend::Advisory);

    let lock = lock_path(&proj, Some(&locks), &no_env)?;
    let recorded: HolderInfo = serde_json::from_slice(&fs::read(holder_path(&lock))?)?;
    assert_eq!(recorded.pid, std::process::id());
    assert!(lock.exists());
    Ok(())
}

// --- 4 ---------------------------------------------------------------------

#[test]
fn stale_pid_advisory_and_excl_never_removed_by_age() -> TestResult {
    let scratch = Scratch::new("stale")?;
    let proj = scratch.dir("proj")?;
    let host = local_hostname();
    let boot = local_boot_id();
    let clock = clock()?;

    // (a) Advisory: a dead pid in the sidecar means nothing, the kernel decides.
    let locks = scratch.path().join("locks-a");
    fs::create_dir_all(&locks)?;
    let lock = lock_path(&proj, Some(&locks), &no_env)?;
    fs::write(&lock, b"")?;
    plant(
        &holder_path(&lock),
        &holder_record(dead_pid()?, &host, boot.clone(), "old"),
    )?;
    let started = Instant::now();
    let guard = acquire_with(
        &proj,
        &opts(&locks, LockBackend::Auto, Duration::from_secs(1)),
        &clock,
        &no_env,
    )?;
    assert!(started.elapsed() < Duration::from_millis(200));
    let recorded: HolderInfo = serde_json::from_slice(&fs::read(holder_path(&lock))?)?;
    assert_eq!(recorded.pid, std::process::id());
    drop(guard);
    assert!(lock.exists());

    // (b) Excl, local dead pid: reclaimed, and release removes only the sentinel.
    let locks = scratch.path().join("locks-b");
    fs::create_dir_all(&locks)?;
    let lock = lock_path(&proj, Some(&locks), &no_env)?;
    let excl = excl_path(&lock);
    fs::write(&lock, b"")?;
    plant(
        &excl,
        &holder_record(dead_pid()?, &host, boot.clone(), "dead"),
    )?;
    let guard = acquire_with(
        &proj,
        &opts(&locks, LockBackend::Excl, Duration::from_secs(1)),
        &clock,
        &no_env,
    )?;
    assert_eq!(guard.backend(), LockBackend::Excl);
    let recorded: HolderInfo = serde_json::from_slice(&fs::read(&excl)?)?;
    assert_eq!(recorded.pid, std::process::id());
    drop(guard);
    assert!(!excl.exists(), "release removes the sentinel");
    assert!(lock.exists());
    assert_eq!(fs::metadata(&lock)?.len(), 0, "the lock file is untouched");

    // (c) Excl, live pid with an ancient timestamp: age never breaks a lock.
    let locks = scratch.path().join("locks-c");
    fs::create_dir_all(&locks)?;
    let lock = lock_path(&proj, Some(&locks), &no_env)?;
    let excl = excl_path(&lock);
    let live = holder_record(std::process::id(), &host, boot.clone(), "live");
    plant(&excl, &live)?;
    let before = fs::read(&excl)?;
    #[cfg(unix)]
    assert_eq!(
        assess_stale(Some(&live), &excl, &host, boot.as_deref()),
        StaleVerdict::Live
    );
    let err = acquire_with(
        &proj,
        &opts(&locks, LockBackend::Excl, Duration::ZERO),
        &clock,
        &no_env,
    )
    .err()
    .ok_or("a live holder must not be displaced")?;
    assert!(matches!(err, LockError::Timeout { .. }), "{err}");
    assert_eq!(err.exit_code(), 3);
    assert_eq!(fs::read(&excl)?, before, "the sentinel must be untouched");

    // (d) Excl, a different boot on this host: the pid is meaningless, reclaim.
    if boot.is_some() {
        let locks = scratch.path().join("locks-d");
        fs::create_dir_all(&locks)?;
        let lock = lock_path(&proj, Some(&locks), &no_env)?;
        let excl = excl_path(&lock);
        let rebooted = holder_record(
            std::process::id(),
            &host,
            Some("00000000-0000-0000-0000-000000000000".to_owned()),
            "rebooted",
        );
        plant(&excl, &rebooted)?;
        assert!(matches!(
            assess_stale(Some(&rebooted), &excl, &host, boot.as_deref()),
            StaleVerdict::ProvablyDead { .. }
        ));
        let guard = acquire_with(
            &proj,
            &opts(&locks, LockBackend::Excl, Duration::from_secs(1)),
            &clock,
            &no_env,
        )?;
        assert_eq!(guard.backend(), LockBackend::Excl);
    }
    Ok(())
}

// --- 4b --------------------------------------------------------------------

/// An older version created the sentinel and was killed before writing the
/// record. It has no holder, so nothing can be alive: once past the grace it is
/// reclaimed and the acquire succeeds, instead of timing out until a human
/// deletes the file. A fresh one is still a writer mid-acquire and is left alone.
#[test]
fn empty_sentinel_left_by_a_killed_writer_is_reclaimed() -> TestResult {
    let scratch = Scratch::new("empty-sentinel")?;
    let proj = scratch.dir("proj")?;
    let locks = scratch.path().join("locks");
    fs::create_dir_all(&locks)?;
    let lock = lock_path(&proj, Some(&locks), &no_env)?;
    let excl = excl_path(&lock);
    let clock = clock()?;

    // Fresh and empty: not reclaimable yet.
    fs::write(&excl, b"")?;
    let err = acquire_with(
        &proj,
        &opts(&locks, LockBackend::Excl, Duration::ZERO),
        &clock,
        &no_env,
    )
    .err()
    .ok_or("a writer that may be mid-acquire must not be displaced")?;
    assert!(matches!(err, LockError::Timeout { .. }), "{err}");
    assert_eq!(fs::metadata(&excl)?.len(), 0, "left untouched");

    // Past the grace: reclaimed, and the new record is complete.
    let long_ago = SystemTime::now() - Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&excl)?
        .set_modified(long_ago)?;
    let guard = acquire_with(
        &proj,
        &opts(&locks, LockBackend::Excl, Duration::from_secs(5)),
        &clock,
        &no_env,
    )?;
    assert_eq!(guard.backend(), LockBackend::Excl);
    let recorded: HolderInfo = serde_json::from_slice(&fs::read(&excl)?)?;
    assert_eq!(recorded.pid, std::process::id());
    drop(guard);
    assert!(!excl.exists(), "release removes the sentinel");
    let leftovers: Vec<_> = fs::read_dir(&locks)?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".tmp.") || name.contains(".stale."))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    Ok(())
}

// --- 5 ---------------------------------------------------------------------

#[test]
fn read_only_lock_dir_exits_2() -> TestResult {
    let scratch = Scratch::new("readonly")?;
    let proj = scratch.dir("proj")?;

    // A path under a regular file cannot be a directory, even for root.
    let file = scratch.path().join("regular-file");
    fs::write(&file, b"not a directory")?;
    let beneath = file.join("locks");
    let out = medha(&beneath)
        .args(["lock", "run"])
        .arg(&proj)
        .args(["--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 2);
    assert!(out.stdout.is_empty());
    assert!(
        text(&out.stderr)?.contains("regular-file"),
        "{:?}",
        out.stderr
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let ro = scratch.dir("ro")?;
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o555))?;
        // Root ignores the mode; only assert when the directory really refuses writes.
        let enforced = fs::File::create(ro.join("probe")).is_err();
        let result = medha(&ro)
            .args(["lock", "run"])
            .arg(&proj)
            .args(["--", "true"])
            .output();
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o755))?;
        let out = result?;
        if enforced {
            assert_eq!(code(&out)?, 2);
            assert!(out.stdout.is_empty());
            let stderr = text(&out.stderr)?;
            assert!(stderr.contains(ro.to_str().ok_or("not UTF-8")?), "{stderr}");
        }
    }
    Ok(())
}

// --- 6 ---------------------------------------------------------------------

#[test]
fn eight_threads_concurrent_acquire_mutual_exclusion() -> TestResult {
    let scratch = Scratch::new("threads")?;
    let (proj, locks) = plain_project(&scratch)?;
    let log = scratch.path().join("log.txt");
    let barrier = Arc::new(Barrier::new(8));
    let active = Arc::new(AtomicUsize::new(0));
    let widest = Arc::new(AtomicUsize::new(0));

    let mut workers = Vec::new();
    for id in 0..8_usize {
        let (proj, locks, log) = (proj.clone(), locks.clone(), log.clone());
        let (barrier, active, widest) = (barrier.clone(), active.clone(), widest.clone());
        workers.push(thread::spawn(move || -> Result<(), String> {
            let clock = clock().map_err(|e| e.to_string())?;
            barrier.wait();
            for _ in 0..3 {
                let guard = acquire_with(
                    &proj,
                    &opts(&locks, LockBackend::Auto, Duration::from_secs(15)),
                    &clock,
                    &no_env,
                )
                .map_err(|e| e.to_string())?;
                widest.fetch_max(active.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(5));
                {
                    use std::io::Write as _;
                    let mut file = fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&log)
                        .map_err(|e| e.to_string())?;
                    writeln!(file, "{id}").map_err(|e| e.to_string())?;
                }
                active.fetch_sub(1, Ordering::SeqCst);
                drop(guard);
            }
            Ok(())
        }));
    }
    for worker in workers {
        worker.join().map_err(|_| "a worker panicked")??;
    }

    assert_eq!(fs::read_to_string(&log)?.lines().count(), 24);
    assert_eq!(
        widest.load(Ordering::SeqCst),
        1,
        "two threads held the lock at once"
    );
    assert!(lock_path(&proj, Some(&locks), &no_env)?.exists());
    Ok(())
}

// --- 7 ---------------------------------------------------------------------

#[test]
fn cross_machine_two_lock_dirs_and_remote_hostname() -> TestResult {
    let scratch = Scratch::new("machines")?;
    let proj = scratch.dir("proj")?;
    let clock = clock()?;

    // (a) Each machine has its own lock directory: neither sees the other's lock.
    let locks_win = scratch.path().join("locks_win");
    let locks_lin = scratch.path().join("locks_lin");
    let held = acquire_with(
        &proj,
        &opts(&locks_win, LockBackend::Auto, Duration::from_secs(1)),
        &clock,
        &no_env,
    )?;
    assert_ne!(
        held.lock_path(),
        lock_path(&proj, Some(&locks_lin), &no_env)?
    );
    let out = medha(&locks_lin)
        .args(["lock", "run"])
        .arg(&proj)
        .args(["--wait", "0", "--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);
    drop(held);

    // (b) A shared directory with a sentinel from another host: never judged.
    let shared = scratch.path().join("shared");
    fs::create_dir_all(&shared)?;
    let lock = lock_path(&proj, Some(&shared), &no_env)?;
    let excl = excl_path(&lock);
    let remote = holder_record(
        dead_pid()?,
        "other-machine.invalid",
        local_boot_id(),
        "remote",
    );
    plant(&excl, &remote)?;
    assert_eq!(
        assess_stale(
            Some(&remote),
            &excl,
            &local_hostname(),
            local_boot_id().as_deref()
        ),
        StaleVerdict::RemoteHost {
            hostname: "other-machine.invalid".to_owned()
        }
    );
    let err = acquire_with(
        &proj,
        &opts(&shared, LockBackend::Excl, Duration::ZERO),
        &clock,
        &no_env,
    )
    .err()
    .ok_or("a remote holder must not be displaced")?;
    assert!(matches!(err, LockError::Timeout { .. }));
    assert_eq!(err.exit_code(), 3);
    let message = err.to_string();
    assert!(message.contains("other-machine.invalid"), "{message}");
    assert!(message.contains("remote host"), "{message}");
    assert!(excl.exists());
    Ok(())
}

// --- 8 ---------------------------------------------------------------------

#[test]
fn reentrancy_same_thread_and_child_process_no_deadlock() -> TestResult {
    let scratch = Scratch::new("reentrant")?;
    let (proj, locks) = plain_project(&scratch)?;
    let clock = clock()?;
    let options = opts(&locks, LockBackend::Auto, Duration::from_secs(5));
    let try_run = |wait: &str| -> Result<i32, Box<dyn Error>> {
        code(
            &medha(&locks)
                .args(["lock", "run"])
                .arg(&proj)
                .args(["--wait", wait, "--", "true"])
                .output()?,
        )
    };

    // (a) The same thread can take it twice; the outer guard keeps the OS lock.
    let outer = acquire_with(&proj, &options, &clock, &no_env)?;
    let inner = acquire_with(&proj, &options, &clock, &no_env)?;
    assert!(!inner.is_borrowed());
    drop(inner);
    assert_eq!(try_run("0")?, 3, "the outer guard must still hold the lock");
    drop(outer);
    assert_eq!(try_run("0")?, 0);

    // (b) A `medha lock run` under `medha lock run` does not wait on its parent.
    let out = medha(&locks)
        .args(["lock", "run"])
        .arg(&proj)
        .args(["--wait", "5", "--", BIN, "lock", "run"])
        .arg(&proj)
        .args(["--wait", "0", "--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);

    // A made-up token does not borrow a live lock; the real one does.
    let held = acquire_with(&proj, &options, &clock, &no_env)?;
    let with_token = |token: &str| -> Result<i32, Box<dyn Error>> {
        code(
            &medha(&locks)
                .env("MEDHA_LOCK_HELD", held.lock_path())
                .env("MEDHA_LOCK_TOKEN", token)
                .args(["lock", "run"])
                .arg(&proj)
                .args(["--wait", "0", "--", "true"])
                .output()?,
        )
    };
    assert_eq!(with_token("fake")?, 3);
    assert_eq!(with_token(&held.holder().token)?, 0);
    Ok(())
}

// --- 9 ---------------------------------------------------------------------

#[test]
fn never_unlink_invariant_same_inode_across_acquires() -> TestResult {
    let scratch = Scratch::new("inode")?;
    let (proj, locks) = plain_project(&scratch)?;
    let clock = clock()?;
    let options = opts(&locks, LockBackend::Auto, Duration::from_secs(5));
    let lock = lock_path(&proj, Some(&locks), &no_env)?;

    #[cfg(unix)]
    fn inode(path: &Path) -> Result<u64, Box<dyn Error>> {
        use std::os::unix::fs::MetadataExt;
        Ok(fs::metadata(path)?.ino())
    }

    drop(acquire_with(&proj, &options, &clock, &no_env)?);
    assert!(lock.exists());
    #[cfg(unix)]
    let first = inode(&lock)?;

    for round in 0..4 {
        if round == 2 {
            // A command that fails still releases the lock and passes its code on.
            let out = medha(&locks)
                .args(["lock", "run"])
                .arg(&proj)
                .args(["--", "false"])
                .output()?;
            assert_eq!(code(&out)?, 1);
            assert!(out.stdout.is_empty());
        } else {
            drop(acquire_with(&proj, &options, &clock, &no_env)?);
        }
        assert!(lock.exists(), "round {round}: the lock file was unlinked");
        #[cfg(unix)]
        assert_eq!(inode(&lock)?, first, "round {round}: the inode changed");
    }
    Ok(())
}

// --- 10 --------------------------------------------------------------------

#[test]
fn synced_folder_and_vault_lock_dir_refused_exit_2() -> TestResult {
    let scratch = Scratch::new("synced")?;
    let clock = clock()?;
    let run_in = |locks: &Path, proj: &Path, allow: bool| -> Result<Output, Box<dyn Error>> {
        let mut cmd = medha(locks);
        if allow {
            cmd.env("MEDHA_LOCK_ALLOW_SYNCED", "1");
        }
        Ok(cmd
            .args(["lock", "run"])
            .arg(proj)
            .args(["--", "true"])
            .output()?)
    };

    // (a) Inside the vault: refused outright.
    let vault = scratch.dir("vault")?;
    let atlas = scratch.dir("vault/medha/atlas")?;
    let inside = vault.join("medha").join("locks");
    let err = acquire_with(
        &atlas,
        &opts(&inside, LockBackend::Auto, Duration::from_secs(1)),
        &clock,
        &no_env,
    )
    .err()
    .ok_or("a lock directory inside the vault must be refused")?;
    assert!(
        matches!(err, LockError::LockDirInSyncedFolder { .. }),
        "{err}"
    );
    assert_eq!(err.exit_code(), 2);
    let out = run_in(&inside, &atlas, false)?;
    assert_eq!(code(&out)?, 2);
    assert!(out.stdout.is_empty());
    assert!(
        !inside.exists(),
        "the refused directory must not be created"
    );

    // (b) Inside a Syncthing folder: refused; (c) unless overridden, then a warning.
    let proj = scratch.dir("proj")?;
    let synced = scratch.dir("synced")?;
    fs::create_dir_all(synced.join(".stfolder"))?;
    let locks = synced.join("locks");
    let out = run_in(&locks, &proj, false)?;
    assert_eq!(code(&out)?, 2);
    assert!(out.stdout.is_empty());
    assert!(!locks.exists());

    let out = run_in(&locks, &proj, true)?;
    assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);
    let stderr = text(&out.stderr)?;
    assert!(
        stderr.contains("warning:") && stderr.contains(".stfolder"),
        "{stderr}"
    );
    Ok(())
}

// --- 11 --------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn sigint_leaves_lock_unlocked_and_exits_130() -> TestResult {
    let scratch = Scratch::new("sigint")?;
    let (proj, locks) = plain_project(&scratch)?;
    let clock = clock()?;

    // (a) An injected flag interrupts the wait, behind a thread and a process.
    let marker = scratch.path().join("ready-a");
    let holder = spawn_holder(&locks, &proj, &marker, |_| {})?;
    let wait_interrupted = move |flag: Arc<AtomicBool>, proj: PathBuf, locks: PathBuf| {
        thread::spawn(move || {
            let mut options = opts(&locks, LockBackend::Auto, Duration::from_secs(30));
            options.interrupt = Some(flag);
            acquire_with(&proj, &options, &clock, &no_env).err()
        })
    };
    let raise = |flag: Arc<AtomicBool>| {
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            flag.store(true, Ordering::SeqCst);
        })
    };
    let started = Instant::now();
    let flag = Arc::new(AtomicBool::new(false));
    let setter = raise(flag.clone());
    let err = wait_interrupted(flag, proj.clone(), locks.clone())
        .join()
        .map_err(|_| "waiter panicked")?
        .ok_or("the wait should have been interrupted")?;
    setter.join().map_err(|_| "setter panicked")?;
    assert!(matches!(err, LockError::Interrupted { .. }), "{err}");
    assert_eq!(err.exit_code(), 130);
    assert!(started.elapsed() < Duration::from_secs(5));
    drop(holder);

    // The same against another thread of this process.
    let mine = acquire_with(
        &proj,
        &opts(&locks, LockBackend::Auto, Duration::from_secs(5)),
        &clock,
        &no_env,
    );
    let mine = mine?;
    let flag = Arc::new(AtomicBool::new(false));
    let setter = raise(flag.clone());
    let err = wait_interrupted(flag, proj.clone(), locks.clone())
        .join()
        .map_err(|_| "waiter panicked")?
        .ok_or("the wait should have been interrupted")?;
    setter.join().map_err(|_| "setter panicked")?;
    assert_eq!(err.exit_code(), 130);
    drop(mine);

    // (b) A real SIGINT, with the advisory and the sentinel backend.
    for (backend, name) in [(None, "advisory"), (Some("excl"), "excl")] {
        let locks = scratch.path().join(format!("locks-{name}"));
        let marker = scratch.path().join(format!("ready-{name}"));
        let mut holder = spawn_holder(&locks, &proj, &marker, |cmd| {
            cmd.args(["--wait", "30"]);
            if let Some(value) = backend {
                cmd.env("MEDHA_LOCK_BACKEND", value);
            }
        })?;
        let lock = lock_path(&proj, Some(&locks), &no_env)?;
        let excl = excl_path(&lock);
        if backend.is_some() {
            assert!(excl.exists(), "{name}: the sentinel exists while held");
        }
        let status = Command::new("kill")
            .args(["-INT", &holder.0.id().to_string()])
            .status()?;
        assert!(status.success());
        let status = holder.0.wait()?;
        assert_eq!(status.code(), Some(130), "{name}");

        assert!(lock.exists(), "{name}: the lock file must not be unlinked");
        assert!(!excl.exists(), "{name}: no orphan sentinel");
        let stray = fs::read_dir(&locks)?
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(stray, 0, "{name}: temp files left behind");
        let out = medha(&locks)
            .args(["lock", "run"])
            .arg(&proj)
            .args(["--wait", "0", "--", "true"])
            .output()?;
        assert_eq!(code(&out)?, 0, "{name}: {}", text(&out.stderr)?);
    }
    Ok(())
}

// --- 12 --------------------------------------------------------------------

#[test]
fn scope_path_normalization_timeout_validation_and_sha256_vectors() -> TestResult {
    let scratch = Scratch::new("scope")?;
    let locks = scratch.path().join("locks");
    let atlas = scratch.dir("vault/medha/atlas")?;
    let other = scratch.dir("vault/medha/other")?;
    let plain = scratch.dir("plain")?;
    fs::write(atlas.join("project.md"), b"# atlas\n")?;

    let path_of = |target: &Path| -> Result<String, Box<dyn Error>> {
        let out = medha(&locks).args(["lock", "path"]).arg(target).output()?;
        assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);
        assert!(out.stderr.is_empty());
        Ok(text(&out.stdout)?.to_owned())
    };
    let shared = path_of(&atlas)?;
    assert_eq!(shared, path_of(&other)?);
    assert_eq!(shared, path_of(&atlas.join("project.md"))?);
    assert_ne!(shared, path_of(&plain)?);
    assert!(shared.ends_with(".lock\n"));
    assert!(!locks.exists(), "`lock path` creates nothing");
    assert_eq!(
        shared.trim_end(),
        lock_path(&atlas, Some(&locks), &no_env)?.to_string_lossy()
    );

    // `lock path` neither reads the timeout nor accepts a missing directory.
    let out = medha(&locks)
        .env("MEDHA_LOCK_TIMEOUT", "lots")
        .args(["lock", "path"])
        .arg(&plain)
        .output()?;
    assert_eq!(code(&out)?, 0);
    let out = medha(&locks)
        .args(["lock", "path"])
        .arg(scratch.path().join("missing"))
        .output()?;
    assert_eq!(code(&out)?, 2);
    assert!(out.stdout.is_empty());

    let run = |configure: &dyn Fn(&mut Command)| -> Result<Output, Box<dyn Error>> {
        let mut cmd = medha(&locks);
        configure(&mut cmd);
        Ok(cmd.output()?)
    };
    let out = run(&|cmd| {
        cmd.env("MEDHA_LOCK_TIMEOUT", "lots")
            .args(["lock", "run"])
            .arg(&plain)
            .args(["--", "true"]);
    })?;
    assert_eq!(code(&out)?, 2);
    assert!(out.stdout.is_empty());
    assert!(text(&out.stderr)?.contains("invalid MEDHA_LOCK_TIMEOUT"));

    for bad in ["-1", "nope"] {
        let out = run(&|cmd| {
            cmd.args(["--wait", bad, "config", "path"]);
        })?;
        assert_eq!(code(&out)?, 2, "--wait {bad}");
        assert!(out.stdout.is_empty());
    }
    let out = run(&|cmd| {
        cmd.env("MEDHA_LOCK_TIMEOUT", "lots")
            .args(["--wait", "0", "lock", "run"])
            .arg(&plain)
            .args(["--", "true"]);
    })?;
    assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);

    let out = run(&|cmd| {
        cmd.env("MEDHA_LOCK_BACKEND", "bogus")
            .args(["lock", "run"])
            .arg(&plain)
            .args(["--", "true"]);
    })?;
    assert_eq!(code(&out)?, 2);

    // A child's flags pass through verbatim after `--`.
    #[cfg(unix)]
    {
        let out = run(&|cmd| {
            cmd.args(["lock", "run"])
                .arg(&plain)
                .args(["--", "sh", "-c", "exit 7"]);
        })?;
        assert_eq!(code(&out)?, 7);
    }

    assert_eq!(sha256_hex_32(b""), "e3b0c44298fc1c149afbf4c8996fb924");
    assert_eq!(sha256_hex_32(b"abc"), "ba7816bf8f01cfea414140de5dae2223");

    // Every lock error keeps its exit code through the conversion.
    let path = PathBuf::from("/x");
    let all = [
        LockError::Timeout {
            path: path.clone(),
            timeout_secs: 1,
            holder_summary: "held by unknown".to_owned(),
        },
        LockError::InvalidPath {
            path: path.clone(),
            reason: "r".to_owned(),
        },
        LockError::InvalidTimeout {
            origin: "--wait",
            value: "v".to_owned(),
        },
        LockError::InvalidBackend {
            value: "v".to_owned(),
        },
        LockError::LockDirUnresolvable {
            reason: "r".to_owned(),
        },
        LockError::LockDirInSyncedFolder {
            lock_dir: path.clone(),
            reason: "r".to_owned(),
        },
        LockError::LockDirUnwritable {
            lock_dir: path.clone(),
            reason: "r".to_owned(),
        },
        LockError::AdvisoryUnsupported {
            path: path.clone(),
            reason: "r".to_owned(),
        },
        LockError::Io {
            path,
            reason: "r".to_owned(),
        },
        LockError::Interrupted {
            context: "c".to_owned(),
        },
    ];
    let expected = [3, 2, 2, 2, 2, 2, 2, 1, 1, 130];
    for (err, want) in all.into_iter().zip(expected) {
        assert_eq!(err.exit_code(), want, "{err}");
        assert_eq!(MedhaError::from(err.clone()).code(), want, "{err}");
    }
    Ok(())
}
