use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::thread;

use crate::lock::error::LockError;
use crate::lock::signal::is_interrupted;

use super::dir::interrupt_error;
use super::{ENV_LOCK_HELD, ENV_LOCK_PID, LockOptions, NAP, acquire_with};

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
