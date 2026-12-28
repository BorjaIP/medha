use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::error::{LoopStop, MedhaError};
use crate::verbs::{
    acceptance_command, command_trust, git_output, io_failure, run_captured, shell,
};

use super::contract::Contract;
use super::format::{digits, is_number, number, whole};
use super::iter::plateaued;
use super::log::Logged;
use super::stop_line;
use super::world::World;

const DEFAULT_SUITE: &str = "bash tests/run.sh";

pub(super) fn measure(
    reason: LoopStop,
    logged: &Logged,
    wall: i64,
    contract: &Contract,
    cap: u64,
    stderr: &mut String,
) -> (String, bool) {
    match reason {
        LoopStop::BudgetUsd => super::usd::measure(logged, contract),
        LoopStop::BudgetTokens => match logged.tokens {
            Some(tokens) => {
                let detail = format!("{}/{}", whole(tokens), contract.tokens);
                let stop = tokens >= contract.tokens as f64;
                (detail, stop)
            }
            None => (format!("unknown/{}", contract.tokens), true),
        },
        LoopStop::BudgetWall => {
            let detail = format!("{wall}s/{}s", contract.wall);
            let stop = wall >= i64::try_from(contract.wall).unwrap_or(i64::MAX);
            (detail, stop)
        }
        LoopStop::BudgetCalls => match logged.calls {
            Some(calls) => {
                let detail = format!("{}/{}", whole(calls), contract.calls);
                let stop = calls >= contract.calls as f64;
                (detail, stop)
            }
            None => (format!("unknown/{}", contract.calls), true),
        },
        LoopStop::BudgetAttempts => {
            let detail = format!("{}/{}", logged.attempts, contract.attempts);
            let stop = logged.attempts >= i64::try_from(contract.attempts).unwrap_or(i64::MAX);
            (detail, stop)
        }
        LoopStop::Stall => {
            let detail = if logged.counts.is_empty() {
                "unknown".to_owned()
            } else {
                logged.counts.join(",")
            };
            let stop = logged.counts.len() == 3
                && logged
                    .counts
                    .iter()
                    .all(|count| digits(count) && count.len() <= 9)
                && number(logged.counts.last().map_or("0", String::as_str)) > 0.0
                && number(logged.counts.last().map_or("0", String::as_str))
                    >= number(logged.counts.first().map_or("0", String::as_str));
            (detail, stop)
        }
        LoopStop::Regression => {
            let ended = if logged.end_kpi.is_empty() {
                &logged.start_kpi
            } else {
                &logged.end_kpi
            };
            let previous = if logged.previous.is_empty() {
                &logged.start_kpi
            } else {
                &logged.previous
            };
            let detail = format!("{ended}/{previous}");
            let stop = match contract.direction.as_str() {
                "up" => number(ended) < number(previous),
                "down" => number(ended) > number(previous),
                _ => false,
            };
            (detail, stop)
        }
        LoopStop::RedBaseline => {
            let baseline = if logged.baseline.is_empty() {
                "unknown"
            } else {
                &logged.baseline
            };
            (format!("{baseline}/0"), logged.baseline != "0")
        }
        LoopStop::Goal => {
            let Some(line) = contract.stop.as_deref() else {
                return (String::new(), false);
            };
            let met = stop_line::goal_met(line, cap, stderr);
            (line.to_owned(), met)
        }
        LoopStop::Gate => (format!("{}/0", logged.gates), logged.gates > 0),
        LoopStop::Plateau => match contract.plateau {
            Some(window) => plateaued(&logged.iters, window, &contract.direction),
            None => (String::new(), false),
        },
    }
}

pub(super) fn run_kpi(world: &World, cap: u64, stderr: &mut String) -> Result<String, MedhaError> {
    let dir = world.run_dir();
    if !dir.is_dir() {
        return Err(MedhaError::Contract(format!(
            "the KPI would run in {}, which does not exist",
            dir.display()
        )));
    }
    let mut kpi = Command::new("bash");
    kpi.arg("-c")
        .arg(&world.contract.kpi)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let command = world.contract.kpi.trim();
    let ran = run_captured(kpi, Duration::from_secs(cap)).map_err(|err| io_failure(&dir, &err))?;
    stderr.push_str(&ran.stderr);
    let Some(code) = ran.code else {
        return Err(MedhaError::Contract(format!(
            "the KPI command was still running at {cap}s and was killed: {command}"
        )));
    };
    if code != 0 {
        return Err(MedhaError::Contract(format!(
            "the KPI command exited {code}: {command}"
        )));
    }
    let value = ran.stdout.trim().to_owned();
    if !is_number(&value) {
        return Err(MedhaError::Contract(format!(
            "the KPI command did not print one number: {command}"
        )));
    }
    Ok(value)
}

pub(super) fn suite_command(world: &World) -> Result<String, MedhaError> {
    let verify = world.dir.join("verify.md");
    let Ok(text) = std::fs::read_to_string(&verify) else {
        return Ok(DEFAULT_SUITE.to_owned());
    };
    let Some(command) = acceptance_command(&text) else {
        return Ok(DEFAULT_SUITE.to_owned());
    };
    command_trust(&text).map_err(|why| {
        MedhaError::Contract(format!(
            "the suite in {} is not approved: {why}",
            verify.display()
        ))
    })?;
    Ok(command)
}

pub(super) fn run_suite(
    dir: &Path,
    suite: &str,
    cap: u64,
    log: Option<&Path>,
) -> Result<i32, MedhaError> {
    let mut command = shell(suite);
    command
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(path) = log {
        let file = std::fs::File::create(path).map_err(|err| io_failure(path, &err))?;
        let copy = file.try_clone().map_err(|err| io_failure(path, &err))?;
        command.stdout(file).stderr(copy);
    }
    let ran =
        run_captured(command, Duration::from_secs(cap)).map_err(|err| io_failure(dir, &err))?;
    ran.code.ok_or_else(|| {
        MedhaError::Contract(format!(
            "the suite was still running at {cap}s and was killed: {suite}"
        ))
    })
}

fn failing_line(line: &str) -> bool {
    ["FAIL", "FAILED", "not ok"].iter().any(|prefix| {
        line.strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t', ':']))
    })
}

pub(super) fn failing_count(log: &Path, code: i32) -> Result<u64, MedhaError> {
    let text = std::fs::read(log).map_err(|err| io_failure(log, &err))?;
    let text = String::from_utf8_lossy(&text);
    let mut count = text.split('\n').filter(|line| failing_line(line)).count();
    if code != 0 && count == 0 {
        count = 1;
    }
    Ok(u64::try_from(count).unwrap_or(u64::MAX))
}

pub(super) fn append_log(log: &Path, text: &str) -> Result<(), MedhaError> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|err| MedhaError::Usage(format!("cannot write {}: {err}", log.display())))?;
    file.write_all(text.as_bytes())
        .map_err(|err| MedhaError::Usage(format!("cannot write {}: {err}", log.display())))
}

pub(super) fn head_sha(dir: &Path) -> String {
    git_output(dir, &["rev-parse", "--short=7", "HEAD"]).unwrap_or_else(|| "no-git".to_owned())
}

pub(super) fn bump_round(text: &str, round: u64) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    let mut closed = false;
    for (index, part) in text.split_inclusive('\n').enumerate() {
        let line = part.strip_suffix('\n').unwrap_or(part);
        let body = line.strip_suffix('\r').unwrap_or(line);
        if index > 0 && body.trim_end_matches([' ', '\t']) == "---" {
            closed = true;
        }
        if !closed
            && body.starts_with("round:")
            && let Some(at) = body.find(|c: char| c.is_ascii_digit())
        {
            let end = body[at..]
                .find(|c: char| !c.is_ascii_digit())
                .map_or(body.len(), |offset| at + offset);
            out.push_str(&line[..at]);
            out.push_str(&round.to_string());
            out.push_str(&line[end..]);
            if part.ends_with('\n') {
                out.push('\n');
            }
            continue;
        }
        out.push_str(part);
    }
    out
}
