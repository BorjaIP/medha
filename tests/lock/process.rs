use std::error::Error;
use std::fs;
use std::process::{Command, Stdio};
use std::time::Duration;

use medha::lock::lock_path;

use super::{
    BIN, Reaper, Scratch, TestResult, acquire_with, code, env_of, medha, options, run_true, text,
    wait_for,
};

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

    let out = medha(&locks)
        .args(["lock", "run"])
        .arg(&proj)
        .args(["--wait", "5", "--", BIN, "lock", "run"])
        .arg(&proj)
        .args(["--wait", "0", "--", "true"])
        .output()?;
    assert_eq!(code(&out)?, 0, "{}", text(&out.stderr)?);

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
