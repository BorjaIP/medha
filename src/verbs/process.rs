use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(crate) const POLL: Duration = Duration::from_millis(20);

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

#[derive(Debug)]
pub enum Ran {
    Exited { code: i32, stdout: String },
    TimedOut,
    SpawnFailed,
}

pub(crate) struct Captured {
    pub(crate) code: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

fn drain<R: Read + Send + 'static>(mut pipe: R) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

pub(crate) fn run_captured(mut command: Command, timeout: Duration) -> std::io::Result<Captured> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn()?;
    let out = child.stdout.take().map(drain);
    let err = child.stderr.take().map(drain);
    let deadline = Instant::now() + timeout;
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status.code().unwrap_or(1)),
            Ok(None) if !crate::lock::is_interrupted() && Instant::now() < deadline => {
                std::thread::sleep(POLL)
            }
            Ok(None) | Err(_) => {
                kill_tree(&mut child);
                break None;
            }
        }
    };
    let text = |handle: Option<std::thread::JoinHandle<String>>| {
        handle
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default()
    };
    Ok(Captured {
        code,
        stdout: text(out),
        stderr: text(err),
    })
}

#[must_use]
pub fn run_with_timeout(mut command: Command, timeout: Duration, capture: bool) -> Ran {
    command.stdin(Stdio::null()).stderr(Stdio::null());
    command.stdout(if capture {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    match run_captured(command, timeout) {
        Ok(Captured {
            code: Some(code),
            stdout,
            ..
        }) => Ran::Exited { code, stdout },
        Ok(_) => Ran::TimedOut,
        Err(_) => Ran::SpawnFailed,
    }
}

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

/// The tree git hashes for an empty tree: `git hash-object -t tree /dev/null`.
pub(crate) const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_empty_tree_is_the_one_git_hashes() -> Result<(), Box<dyn std::error::Error>> {
        let out = Command::new("git")
            .args(["hash-object", "-t", "tree", "/dev/null"])
            .output()?;
        assert!(out.status.success(), "git hash-object: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            EMPTY_TREE,
            "a 39-character hash makes git say 'Not a valid object name'"
        );
        Ok(())
    }
}
