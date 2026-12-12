//! How a verb starts and supervises the child processes it runs.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How often a child process is looked at while waiting for it.
pub(crate) const POLL: Duration = Duration::from_millis(20);

/// `line` run through the shell as written: `bash -c`, or `cmd /C` on Windows.
#[must_use]
pub(crate) fn shell(line: &str) -> Command {
    let (program, flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("bash", "-c")
    };
    let mut command = Command::new(program);
    command.arg(flag).arg(line);
    command
}

/// How a supervised child ended.
#[derive(Debug)]
pub enum Ran {
    Exited { code: i32, stdout: String },
    TimedOut,
    SpawnFailed,
}

/// Run `command` with no stdin, no stderr and (unless `capture`) no stdout,
/// polling it every 20 ms and killing it, with the processes it started, when
/// `timeout` runs out.
#[must_use]
pub fn run_with_timeout(mut command: Command, timeout: Duration, capture: bool) -> Ran {
    command.stdin(Stdio::null()).stderr(Stdio::null());
    command.stdout(if capture {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let Ok(mut child) = command.spawn() else {
        return Ran::SpawnFailed;
    };
    let reader = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut stdout = String::new();
            let _ = pipe.read_to_string(&mut stdout);
            stdout
        })
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ran::Exited {
                    code: status.code().unwrap_or(1),
                    stdout: reader
                        .and_then(|reader| reader.join().ok())
                        .unwrap_or_default(),
                };
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            Ok(None) | Err(_) => {
                kill_tree(&mut child);
                return Ran::TimedOut;
            }
        }
    }
}

/// Kill the child and, on Unix, the process group it leads.
pub(crate) fn kill_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-s", "KILL", "--", &format!("-{}", child.id())])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Run `git -C <repo> <args...>` and return its stdout, line ends trimmed, when it succeeds.
#[must_use]
pub fn git_output(repo: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim_end_matches(['\r', '\n'])
            .to_owned()
    })
}
