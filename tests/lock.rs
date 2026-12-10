//! The vault lock: a `<cksum>.lock` directory made with `mkdir`, as the shell
//! script and the plugin make it. Real processes, real threads, real signals;
//! the ones that need a long-lived holder or a signal drive `sh`, so they are
//! Unix-only.

use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use medha::error::MedhaError;
use medha::lock::{LockError, LockOptions, acquire_with, lock_path};

type TestResult = Result<(), Box<dyn Error>>;

const BIN: &str = env!("CARGO_BIN_EXE_medha");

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

/// The environment the library sees: the lock directory and nothing else.
fn env_of(locks: &Path) -> impl Fn(&str) -> Option<OsString> {
    let locks = locks.to_path_buf();
    move |name| (name == "MEDHA_LOCK_DIR").then(|| locks.clone().into_os_string())
}

fn options(wait: Duration) -> LockOptions {
    LockOptions {
        timeout: wait,
        grace_secs: 2,
        debug: false,
    }
}

/// The binary with every lock variable cleared, so the host never leaks in.
fn medha(locks: &Path) -> Command {
    let mut cmd = Command::new(BIN);
    for var in [
        "MEDHA_LOCK_TIMEOUT",
        "MEDHA_LOCK_DEBUG",
        "MEDHA_LOCK_GRACE_SECONDS",
        "MEDHA_LOCK_HELD",
        "MEDHA_LOCK_PID",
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

fn run_true(locks: &Path, proj: &Path, wait: &str) -> Result<Output, Box<dyn Error>> {
    Ok(medha(locks)
        .args(["lock", "run"])
        .arg(proj)
        .args(["--wait", wait, "--", "true"])
        .output()?)
}

/// A pid that is not running: a process that exited a moment ago.
fn dead_pid() -> Result<u32, Box<dyn Error>> {
    let mut child = Command::new(BIN)
        .arg("--version")
        .stdout(Stdio::null())
        .spawn()?;
    let pid = child.id();
    child.wait()?;
    Ok(pid)
}

/// Plant a lock directory the way another writer would have left it.
fn plant(lock: &Path, pid: u32, started: u64) -> TestResult {
    fs::create_dir_all(lock)?;
    fs::write(lock.join("pid"), format!("{pid}\n"))?;
    fs::write(lock.join("started"), format!("{started}\n"))?;
    Ok(())
}

fn now_secs() -> Result<u64, Box<dyn Error>> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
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

#[test]
fn eight_threads_exclude_each_other_and_leave_no_directory() -> TestResult {
    let scratch = Scratch::new("threads")?;
    let (proj, locks) = (scratch.dir("proj")?, scratch.path().join("locks"));
    let barrier = Arc::new(Barrier::new(8));
    let (active, widest) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));

    let workers: Vec<_> = (0..8)
        .map(|_| {
            let (proj, locks) = (proj.clone(), locks.clone());
            let (barrier, active, widest) = (barrier.clone(), active.clone(), widest.clone());
            thread::spawn(move || -> Result<(), String> {
                barrier.wait();
                for _ in 0..3 {
                    let guard =
                        acquire_with(&proj, &options(Duration::from_secs(15)), &env_of(&locks))
                            .map_err(|e| e.to_string())?;
                    widest.fetch_max(active.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    thread::sleep(Duration::from_millis(5));
                    active.fetch_sub(1, Ordering::SeqCst);
                    drop(guard);
                }
                Ok(())
            })
        })
        .collect();
    for worker in workers {
        worker.join().map_err(|_| "a worker panicked")??;
    }

    assert_eq!(
        widest.load(Ordering::SeqCst),
        1,
        "two threads held the lock at once"
    );
    assert!(!lock_path(&proj, &env_of(&locks))?.exists());
    Ok(())
}

#[test]
fn lock_is_a_directory_with_pid_and_started() -> TestResult {
    let scratch = Scratch::new("shape")?;
    let (proj, locks) = (scratch.dir("proj")?, scratch.path().join("locks"));
    let env = env_of(&locks);
    let guard = acquire_with(&proj, &options(Duration::from_secs(5)), &env)?;
    let lock = lock_path(&proj, &env)?;
    assert!(lock.is_dir());
    assert_eq!(
        fs::read_to_string(lock.join("pid"))?.trim(),
        std::process::id().to_string()
    );
    assert!(
        fs::read_to_string(lock.join("started"))?
            .trim()
            .parse::<u64>()
            .is_ok()
    );
    drop(guard);
    assert!(!lock.exists());
    Ok(())
}

#[test]
fn a_running_pid_is_never_stale_however_old() -> TestResult {
    let scratch = Scratch::new("live")?;
    let (proj, locks) = (scratch.dir("proj")?, scratch.path().join("locks"));
    let env = env_of(&locks);
    let lock = lock_path(&proj, &env)?;
    plant(&lock, std::process::id(), 1)?;

    let started = Instant::now();
    let err = acquire_with(&proj, &options(Duration::from_secs(1)), &env)
        .err()
        .ok_or("a lock held by a live pid was taken")?;
    assert!(matches!(err, LockError::Timeout { .. }), "{err}");
    assert_eq!(err.exit_code(), 3);
    let message = err.to_string();
    assert!(message.contains(&lock.display().to_string()), "{message}");
    assert!(
        message.contains(&std::process::id().to_string()),
        "{message}"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(lock.is_dir());

    let out = run_true(&locks, &proj, "1")?;
    assert_eq!(code(&out)?, 3);
    assert!(text(&out.stderr)?.contains("timed out"));
    Ok(())
}

#[test]
fn a_dead_owner_is_reclaimed_and_reported() -> TestResult {
    let scratch = Scratch::new("stale")?;
    let (proj, locks) = (scratch.dir("proj")?, scratch.path().join("locks"));
    let lock = lock_path(&proj, &env_of(&locks))?;
    for age in [400, 5] {
        plant(&lock, dead_pid()?, now_secs()? - age)?;
        let out = run_true(&locks, &proj, "2")?;
        assert_eq!(code(&out)?, 0, "age {age}: {}", text(&out.stderr)?);
        assert!(
            text(&out.stderr)?.contains(&format!("reclaimed stale lock {}", lock.display())),
            "age {age}: {}",
            text(&out.stderr)?
        );
        assert!(!lock.exists());
    }
    Ok(())
}

#[test]
fn a_directory_with_no_pid_yet_is_a_writer_mid_acquire() -> TestResult {
    let scratch = Scratch::new("half")?;
    let (proj, locks) = (scratch.dir("proj")?, scratch.path().join("locks"));
    let lock = lock_path(&proj, &env_of(&locks))?;
    fs::create_dir_all(&lock)?;
    let out = medha(&locks)
        .env("MEDHA_LOCK_GRACE_SECONDS", "30")
        .args(["lock", "run"])
        .arg(&proj)
        .args(["--wait", "1", "--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 3);
    assert!(lock.is_dir(), "the contender must wait, not steal");
    Ok(())
}

#[cfg(unix)]
#[test]
fn reentrancy_in_a_thread_and_in_a_child_process() -> TestResult {
    let scratch = Scratch::new("reentrant")?;
    let (proj, locks) = (scratch.dir("proj")?, scratch.path().join("locks"));
    let env = env_of(&locks);
    let opts = options(Duration::from_secs(5));

    let outer = acquire_with(&proj, &opts, &env)?;
    let inner = acquire_with(&proj, &opts, &env)?;
    drop(inner);
    assert_eq!(
        code(&run_true(&locks, &proj, "0")?)?,
        3,
        "the outer guard must still hold it"
    );
    drop(outer);
    assert_eq!(code(&run_true(&locks, &proj, "0")?)?, 0);

    // A `medha lock run` under `medha lock run` does not wait on its parent.
    let out = medha(&locks)
        .args(["lock", "run"])
        .arg(&proj)
        .args(["--wait", "5", "--", BIN, "lock", "run"])
        .arg(&proj)
        .args(["--wait", "0", "--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);

    // The pair is only believed while the lock still names that pid.
    let held = acquire_with(&proj, &opts, &env)?;
    let with_pid = |pid: &str| -> Result<i32, Box<dyn Error>> {
        code(
            &medha(&locks)
                .env("MEDHA_LOCK_HELD", held.lock_path())
                .env("MEDHA_LOCK_PID", pid)
                .args(["lock", "run"])
                .arg(&proj)
                .args(["--wait", "0", "--", "true"])
                .output()?,
        )
    };
    assert_eq!(with_pid("1")?, 3);
    assert_eq!(with_pid(&std::process::id().to_string())?, 0);
    Ok(())
}

#[cfg(unix)]
#[test]
fn sigint_kills_the_child_releases_the_lock_and_exits_130() -> TestResult {
    let scratch = Scratch::new("sigint")?;
    let (proj, locks) = (scratch.dir("proj")?, scratch.path().join("locks"));
    let marker = scratch.path().join("ready");
    let lock = lock_path(&proj, &env_of(&locks))?;
    let mut holder = Reaper(
        medha(&locks)
            .args(["lock", "run"])
            .arg(&proj)
            .args(["--wait", "30", "--", "sh", "-c"])
            .arg(r#"touch "$1"; sleep 30"#)
            .arg("_")
            .arg(&marker)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?,
    );
    wait_for(&marker)?;
    assert!(lock.is_dir());

    assert!(
        Command::new("kill")
            .args(["-INT", &holder.0.id().to_string()])
            .status()?
            .success()
    );
    assert_eq!(holder.0.wait()?.code(), Some(130));

    assert!(
        !lock.exists(),
        "the lock directory must go with the process"
    );
    let leftovers = fs::read_dir(&locks)?.filter_map(Result::ok).count();
    assert_eq!(leftovers, 0, "nothing may be left in the lock directory");
    assert_eq!(code(&run_true(&locks, &proj, "0")?)?, 0);
    Ok(())
}

#[test]
fn scope_path_and_timeout_validation() -> TestResult {
    let scratch = Scratch::new("scope")?;
    let locks = scratch.path().join("locks");
    let atlas = scratch.dir("vault/medha/atlas")?;
    let other = scratch.dir("vault/medha/other")?;
    let plain = scratch.dir("plain")?;
    fs::write(atlas.join("project.md"), b"# atlas\n")?;

    let path_of = |target: &Path| -> Result<String, Box<dyn Error>> {
        let out = medha(&locks).args(["lock", "path"]).arg(target).output()?;
        assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);
        Ok(text(&out.stdout)?.to_owned())
    };
    let shared = path_of(&atlas)?;
    assert_eq!(shared, path_of(&other)?);
    assert_eq!(shared, path_of(&atlas.join("project.md"))?);
    assert_ne!(shared, path_of(&plain)?);
    assert!(shared.ends_with(".lock\n"));
    assert!(!locks.exists(), "`lock path` creates nothing");

    let out = medha(&locks)
        .args(["lock", "path"])
        .arg(scratch.path().join("missing"))
        .output()?;
    assert_eq!(code(&out)?, 2);

    let out = medha(&locks)
        .env("MEDHA_LOCK_TIMEOUT", "lots")
        .args(["lock", "run"])
        .arg(&plain)
        .args(["--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 2);
    assert!(text(&out.stderr)?.contains("invalid MEDHA_LOCK_TIMEOUT"));

    // A valid flag beats a bad variable, and the child's flags pass through.
    let out = medha(&locks)
        .env("MEDHA_LOCK_TIMEOUT", "lots")
        .args(["--wait", "0", "lock", "run"])
        .arg(&plain)
        .args(["--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);
    #[cfg(unix)]
    {
        let out = medha(&locks)
            .args(["lock", "run"])
            .arg(&plain)
            .args(["--", "sh", "-c", "exit 7"])
            .output()?;
        assert_eq!(code(&out)?, 7);
    }
    Ok(())
}

#[test]
fn every_lock_error_keeps_its_exit_code() {
    let path = PathBuf::from("/x");
    let all = [
        LockError::Timeout {
            path: path.clone(),
            timeout_secs: 1,
            holder: "unknown".to_owned(),
        },
        LockError::InvalidPath {
            path: path.clone(),
            reason: "r".to_owned(),
        },
        LockError::InvalidTimeout {
            origin: "--wait",
            value: "v".to_owned(),
        },
        LockError::LockDirUnresolvable {
            reason: "r".to_owned(),
        },
        LockError::LockDirUnwritable {
            lock_dir: path.clone(),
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
    for (err, want) in all.into_iter().zip([3, 2, 2, 2, 2, 1, 130]) {
        assert_eq!(err.exit_code(), want, "{err}");
        assert_eq!(MedhaError::from(err.clone()).code(), want, "{err}");
    }
}
