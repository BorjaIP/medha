use std::ffi::OsString;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chrono::{NaiveDateTime, NaiveTime};
use serde_json::Value;

use crate::cli::{Cli, NightlyArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::lock::{self, LockOptions};
use crate::verbs::VerbOutput;

const USAGE: &str = "usage: medha nightly install <vault> [--repo owner/name]
       medha nightly check   <vault> [--repo owner/name]
       medha nightly guard   [--peer host:port] [--until HH:MM] [--retry seconds]";
const DEFAULT_REPO: &str = "BorjaIP/medha";
const ASSETS: [&str; 3] = ["main.js", "manifest.json", "styles.css"];
const ENV_PEER: &str = "MEDHA_PEER";
const DEFAULT_PEER: &str = "192.168.1.105:9990";
const PEER_TIMEOUT: Duration = Duration::from_secs(3);
const RETRY_PAUSE: Duration = Duration::from_secs(5);
const MIN_WINDOW: i64 = 30 * 60;

fn usage() -> MedhaError {
    MedhaError::Usage(USAGE.to_owned())
}

fn curl(url: &str) -> Option<Vec<u8>> {
    let output = Command::new("curl")
        .args(["-fsSL", url])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

fn release_name(release: &str) -> String {
    for line in release.lines() {
        let Some((_, rest)) = line.split_once("\"name\":") else {
            continue;
        };
        let Some(title) = rest.trim_start().strip_prefix("\"nightly (") else {
            continue;
        };
        let cut = title.find([')', '"']).unwrap_or(title.len());
        return title.get(..cut).unwrap_or(title).to_owned();
    }
    String::new()
}

fn nightly_name(repo: &str) -> String {
    let url = format!("https://api.github.com/repos/{repo}/releases/tags/nightly");
    release_name(&String::from_utf8_lossy(&curl(&url).unwrap_or_default()))
}

fn short_sha(name: &str) -> &str {
    name.rsplit('+').next().unwrap_or_default()
}

fn manifest_version(manifest: &Path) -> Option<String> {
    let bytes = std::fs::read(manifest).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.get("version")?.as_str().map(str::to_owned)
}

fn check_asset(asset: &str, body: &[u8]) -> Result<(), MedhaError> {
    if asset.ends_with(".json") {
        return serde_json::from_slice::<Value>(body)
            .map(|_| ())
            .map_err(|_| MedhaError::Failure(format!("{asset} is not valid JSON")));
    }
    if body
        .windows(5)
        .any(|window| window.eq_ignore_ascii_case(b"<html"))
    {
        return Err(MedhaError::Failure(format!(
            "{asset} looks like an error page"
        )));
    }
    Ok(())
}

struct Workdir(PathBuf);

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn install(
    vault: &Path,
    repo: &str,
    options: &LockOptions,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let target = vault.join(".obsidian").join("plugins").join("medha");
    let _guard = lock::acquire_with(vault, options, env)?;
    std::fs::create_dir_all(&target)
        .map_err(|err| MedhaError::Failure(format!("cannot create {}: {err}", target.display())))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let work =
        Workdir(std::env::temp_dir().join(format!("medha-nightly-{}-{nanos}", std::process::id())));
    std::fs::create_dir_all(&work.0)
        .map_err(|err| MedhaError::Failure(format!("no temp directory: {err}")))?;

    for asset in ASSETS {
        let url = format!("https://github.com/{repo}/releases/download/nightly/{asset}");
        let body = curl(&url).ok_or_else(|| {
            MedhaError::Failure(format!(
                "could not download {asset} from the nightly release"
            ))
        })?;
        check_asset(asset, &body)?;
        let path = work.0.join(asset);
        std::fs::write(&path, &body).map_err(|err| {
            MedhaError::Failure(format!("cannot write {}: {err}", path.display()))
        })?;
    }
    for asset in ASSETS {
        let to = target.join(asset);
        std::fs::copy(work.0.join(asset), &to)
            .map_err(|err| MedhaError::Failure(format!("cannot write {}: {err}", to.display())))?;
    }

    let version = manifest_version(&target.join("manifest.json")).unwrap_or_default();
    let note = format!("nightly {version} from {}", nightly_name(repo));
    let path = target.join("NIGHTLY.txt");
    std::fs::write(&path, format!("{note}\n"))
        .map_err(|err| MedhaError::Failure(format!("cannot write {}: {err}", path.display())))?;
    Ok(VerbOutput::new(
        format!(
            "installed nightly {note} into {}\nreload Obsidian (Ctrl+R) or toggle the plugin off and on\n",
            target.display()
        ),
        String::new(),
    ))
}

fn check(vault: &Path, repo: &str) -> VerbOutput {
    let manifest = vault
        .join(".obsidian")
        .join("plugins")
        .join("medha")
        .join("manifest.json");
    let have = manifest_version(&manifest);
    let stdout = format!(
        "vault:  {}\nnightly: {} ({repo})\n",
        have.as_deref().unwrap_or("not installed"),
        short_sha(&nightly_name(repo))
    );
    VerbOutput {
        stdout,
        stderr: String::new(),
        exit_code: u8::from(have.is_none()),
    }
}

/// A real connect, because the night that died had a healthy config and a suspended peer:
/// nothing but the handshake tells those apart.
fn peer_awake(peer: &str) -> Result<(), String> {
    let addrs = peer
        .to_socket_addrs()
        .map_err(|err| format!("{peer}: {err}"))?;
    let mut why = format!("{peer}: no address");
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, PEER_TIMEOUT) {
            Ok(_) => return Ok(()),
            Err(err) => why = format!("{addr}: {err}"),
        }
    }
    Err(why)
}

fn minutes(seconds: i64) -> String {
    let whole = seconds / 60;
    if whole >= 60 {
        format!("{}h {:02}m", whole / 60, whole % 60)
    } else {
        format!("{whole}m")
    }
}

/// Seconds from `now` to the next time the clock reads `until`, so a night that
/// crosses midnight is measured forward instead of ending before it starts.
fn window(now: NaiveDateTime, until: &str) -> Result<i64, MedhaError> {
    let at = NaiveTime::parse_from_str(until, "%H:%M")
        .ok()
        .filter(|at| at.format("%H:%M").to_string() == until)
        .ok_or_else(|| {
            MedhaError::Usage(format!(
                "--until: cannot parse {until:?}, expected \"HH:MM\""
            ))
        })?;
    let mut end = NaiveDateTime::new(now.date(), at);
    if end <= now {
        end += chrono::Duration::days(1);
    }
    Ok((end - now).num_seconds())
}

fn guard(
    args: &NightlyArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let peer = args
        .peer
        .clone()
        .or_else(|| {
            env(ENV_PEER)
                .filter(|value| !value.is_empty())
                .map(|value| value.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| DEFAULT_PEER.to_owned());
    let budget = Duration::from_secs(args.retry.unwrap_or(0));
    let started = Instant::now();
    let mut stderr = String::new();
    loop {
        match peer_awake(&peer) {
            Ok(()) => break,
            Err(why) => {
                let left = budget.saturating_sub(started.elapsed());
                if left.is_zero() {
                    return Err(MedhaError::Failure(format!("executor peer {why}")));
                }
                stderr.push_str(&format!(
                    "medha: {why}; retrying, {}s left\n",
                    left.as_secs()
                ));
                std::thread::sleep(RETRY_PAUSE.min(left));
            }
        }
    }
    let mut stdout = format!("peer {peer} awake\n");
    if let Some(until) = args.until.as_deref() {
        let seconds = window(clock.now(), until)?;
        if seconds < MIN_WINDOW {
            return Err(MedhaError::Refusal(format!(
                "{} left before {until}; a night needs at least {}m, so nothing was started",
                minutes(seconds),
                MIN_WINDOW / 60
            )));
        }
        stdout.push_str(&format!("window {} until {until}\n", minutes(seconds)));
    }
    Ok(VerbOutput {
        stdout,
        stderr,
        exit_code: 0,
    })
}

pub fn run(
    cli: &Cli,
    args: &NightlyArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let Some(command) = args.first.as_deref() else {
        return Err(usage());
    };
    if command == "guard" {
        if args.second.is_some() {
            return Err(usage());
        }
        return guard(args, clock, env);
    }
    if args.peer.is_some() || args.until.is_some() || args.retry.is_some() {
        return Err(usage());
    }
    let Some(vault) = args.second.as_deref() else {
        return Err(usage());
    };
    let vault = Path::new(vault);
    if !vault.join(".obsidian").is_dir() {
        return Err(MedhaError::Failure(format!(
            "{} does not look like a vault (no .obsidian/)",
            vault.display()
        )));
    }
    let repo = args.repo.as_deref().unwrap_or(DEFAULT_REPO);
    match command {
        "check" => Ok(check(vault, repo)),
        "install" => {
            let options = LockOptions::from_env(env, cli.wait.as_deref())?;
            install(vault, repo, &options, env)
        }
        _ => Err(usage()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_page_or_a_bad_manifest_never_becomes_the_plugin() {
        for asset in ["main.js", "styles.css"] {
            assert!(
                check_asset(asset, b"<!DOCTYPE html><HTML>404").is_err(),
                "{asset}"
            );
            assert!(check_asset(asset, b"console.log('ok')").is_ok(), "{asset}");
        }
        assert!(check_asset("manifest.json", b"{\"version\": ").is_err());
        assert!(check_asset("manifest.json", b"{\"version\":\"0.6.3\"}").is_ok());
    }

    #[test]
    fn a_window_ends_tomorrow_when_the_time_has_already_passed() {
        let at = |text: &str| NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").ok();
        let window_of = |now: &str, until: &str| at(now).map(|now| window(now, until).ok());
        assert_eq!(window_of("2026-12-10 23:00", "06:00"), Some(Some(7 * 3600)));
        assert_eq!(window_of("2026-12-10 23:50", "00:10"), Some(Some(20 * 60)));
        assert_eq!(
            window_of("2026-12-10 10:00", "10:00"),
            Some(Some(24 * 3600))
        );
        assert_eq!(window_of("2026-12-10 10:00", "6:00"), Some(None));
        assert_eq!(minutes(20 * 60), "20m");
        assert_eq!(minutes(7 * 3600), "7h 00m");
    }

    #[test]
    fn the_name_is_the_version_and_the_sha() {
        let release = "{\"tag_name\": \"nightly\",\n  \"name\":  \"nightly (0.6.3+abc1234)\"}";
        assert_eq!(release_name(release), "0.6.3+abc1234");
        assert_eq!(short_sha("0.6.3+abc1234"), "abc1234");
        assert_eq!(short_sha("0.6.3"), "0.6.3");
        assert_eq!(release_name("{\"name\": \"nightly\"}"), "");
        assert_eq!(release_name(""), "");
    }
}
