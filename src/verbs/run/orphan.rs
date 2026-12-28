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
        .args(["-ww", "-p", &pid.to_string(), "-o", "pgid=,stat=,lstart="])
        .output()
        .map_err(|_| unavailable())?;
    if !out.status.success() {
        return if check_pid_liveness(pid) == ProcessLiveness::Dead {
            Ok(None)
        } else {
            Err(unavailable())
        };
    }
    if out
        .stdout
        .split(u8::is_ascii_whitespace)
        .filter(|s| !s.is_empty())
        .nth(1)
        .is_some_and(|stat| stat.starts_with(b"Z"))
    {
        return Ok(None);
    }
    fingerprint(pid, &out.stdout)
        .map(Some)
        .ok_or_else(unavailable)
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
    let start = rest
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty())
        .skip(1)
        .take(5)
        .collect::<Vec<_>>();
    (start.len() == 5).then(|| format!("lstart:{}", sha256_hex(&start.join(&b' '))))
}

pub(super) fn capture(pid: u32) -> String {
    sleep(Duration::from_millis(10));
    identity(pid)
        .ok()
        .flatten()
        .unwrap_or_else(|| "unknown".into())
}

pub(super) fn cleanup(pid: u32, recorded: &str, report: &mut String) -> Result<(), MedhaError> {
    let unavailable = || MedhaError::Failure(format!("cannot identify driver pgid {pid}"));
    if pid < 2 || pid > i32::MAX as u32 || pid == std::process::id() {
        return Err(unavailable());
    }
    if check_pid_liveness(pid) == ProcessLiveness::Dead {
        report.push_str(&format!("skipped pgid {pid} (gone)\n"));
        return Ok(());
    }
    if !recorded
        .strip_prefix("lstart:")
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(unavailable());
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
    fn only_leader_start_matters_across_exec() {
        let id = fingerprint(42, b" 42 S Mon Jan 12 12:00:00 2026 driver \xff\n");
        assert!(id.is_some());
        assert_eq!(
            id,
            fingerprint(42, b"42 R+ Mon Jan 12 12:00:00 2026 driver \xff\n")
        );
        assert_eq!(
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
