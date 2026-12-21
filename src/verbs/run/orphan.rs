use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use crate::error::MedhaError;
use crate::lock::{ProcessLiveness, check_pid_liveness, sha256_hex};

const SIGNAL_GRACE: Duration = Duration::from_millis(250);

fn identity(pid: u32) -> Result<Option<String>, MedhaError> {
    let unavailable = || MedhaError::Failure(format!("cannot identify driver pgid {pid}"));
    let out = Command::new("/bin/ps")
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .args([
            "-ww",
            "-p",
            &pid.to_string(),
            "-o",
            "pgid=,stat=,lstart=,command=",
        ])
        .output()
        .map_err(|_| unavailable())?;
    if !out.status.success() {
        return if check_pid_liveness(pid) == ProcessLiveness::Dead {
            Ok(None)
        } else {
            Err(unavailable())
        };
    }
    Ok(fingerprint(pid, &out.stdout))
}

fn fingerprint(pid: u32, line: &[u8]) -> Option<String> {
    let mut fields = line.trim_ascii_start().splitn(2, u8::is_ascii_whitespace);
    if fields.next()? != pid.to_string().as_bytes() {
        return None;
    }
    let rest = fields.next()?.trim_ascii_start();
    if rest.starts_with(b"Z") {
        return None;
    }
    let offset = rest.iter().position(u8::is_ascii_whitespace)?;
    let command = rest[offset..].trim_ascii_start();
    (command
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty())
        .count()
        >= 6)
        .then(|| sha256_hex(command))
}

pub(super) fn capture(pid: u32) -> String {
    sleep(Duration::from_millis(10));
    identity(pid)
        .ok()
        .flatten()
        .unwrap_or_else(|| "unknown".into())
}

pub(super) fn cleanup(pid: u32, recorded: &str, report: &mut String) -> Result<(), MedhaError> {
    if pid < 2 || pid > i32::MAX as u32 || pid == std::process::id() || recorded.len() != 64 {
        report.push_str(&format!("skipped pgid {pid} (unverified)\n"));
        return Ok(());
    }
    let matches = || identity(pid).map(|id| id.as_deref() == Some(recorded));
    let signal = |signal: &str| {
        let _ = Command::new("/bin/kill")
            .args(["-s", signal, "--", &format!("-{pid}")])
            .output();
        sleep(SIGNAL_GRACE);
    };
    if let Some(signal) = terminate(pid, matches, signal)? {
        report.push_str(&format!("killed pgid {pid} ({signal})\n"));
    } else {
        report.push_str(&format!("skipped pgid {pid} (gone or identity changed)\n"));
    }
    Ok(())
}

fn terminate(
    pid: u32,
    mut matches: impl FnMut() -> Result<bool, MedhaError>,
    mut send: impl FnMut(&'static str),
) -> Result<Option<&'static str>, MedhaError> {
    if !matches()? {
        return Ok(None);
    }
    for signal in ["TERM", "KILL"] {
        send(signal);
        if !matches()? {
            return Ok(Some(signal));
        }
    }
    Err(MedhaError::Failure(format!(
        "driver pgid {pid} survived SIGKILL"
    )))
}

#[cfg(test)]
mod tests {
    use super::{fingerprint, terminate};

    #[test]
    fn exact_leader_start_and_command_not_state() {
        let id = fingerprint(42, b" 42 S Mon Jan 12 12:00:00 2026 driver \xff\n");
        assert!(id.is_some());
        assert_eq!(
            id,
            fingerprint(42, b"42 R+ Mon Jan 12 12:00:00 2026 driver \xff\n")
        );
        assert_ne!(
            id,
            fingerprint(42, b"42 S Mon Jan 12 12:00:00 2026 driver \xfe\n")
        );
        assert_ne!(
            id,
            fingerprint(42, b"42 S Mon Jan 12 12:00:01 2026 driver \xff\n")
        );
        assert_eq!(
            None,
            fingerprint(43, b"42 S Mon Jan 12 12:00:00 2026 driver \xff\n")
        );
        assert_eq!(
            None,
            fingerprint(42, b"42 Z Mon Jan 12 12:00:00 2026 driver \xff\n")
        );
    }

    #[test]
    fn rechecks_identity_before_each_signal() {
        for (alive, expected) in [(0, vec![]), (1, vec!["TERM"]), (2, vec!["TERM", "KILL"])] {
            let mut checks = 0;
            let mut signals = Vec::new();
            let result = terminate(
                42,
                || {
                    checks += 1;
                    Ok(checks <= alive)
                },
                |signal| signals.push(signal),
            );
            assert!(result.is_ok());
            assert_eq!(signals, expected);
        }
    }
}
