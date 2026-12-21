use std::ffi::OsString;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::cli::Cli;
use crate::error::MedhaError;
use crate::lock;
use crate::verbs::{io_failure, run_captured};

use super::format::{is_number, number};
use super::log::current_round;
use super::measure::append_log;
use super::stop_line;
use super::world::World;

const UNREADABLE: &str = "unreadable";

fn read_kpi(
    world: &World,
    cap: u64,
    stderr: &mut String,
) -> Result<(String, &'static str), MedhaError> {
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
    let ran = run_captured(kpi, Duration::from_secs(cap)).map_err(|err| io_failure(&dir, &err))?;
    stderr.push_str(&ran.stderr);
    if ran.code != Some(0) {
        return Ok((UNREADABLE.to_owned(), "failed"));
    }
    let value = ran.stdout.trim();
    if is_number(value) {
        Ok((value.to_owned(), "ok"))
    } else {
        Ok((UNREADABLE.to_owned(), "ok"))
    }
}

fn already_ended(world: &World) -> MedhaError {
    MedhaError::Usage(format!("round {} already ended", world.contract.round))
}

pub(super) fn iter_end(
    world: &World,
    cli: &Cli,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
    stderr: &mut String,
) -> Result<String, MedhaError> {
    if !current_round(world)?.end.is_empty() {
        return Err(already_ended(world));
    }
    let (reading, outcome) = read_kpi(world, stop_line::stop_timeout(env), stderr)?;
    let options = world.options(cli, env)?;
    let guard = lock::acquire_with(&world.dir, &options, env)?;
    let logged = current_round(world)?;
    if !logged.end.is_empty() {
        return Err(already_ended(world));
    }
    let iteration = logged.iters.len() + 1;
    append_log(
        &world.log,
        &format!("**Iter:** {iteration} · {now} · kpi {reading} · {outcome}\n"),
    )?;
    drop(guard);
    Ok(format!("iter {iteration} · kpi {reading} · {outcome}\n"))
}

fn moved(direction: &str, value: f64, base: f64) -> bool {
    match direction {
        "up" => value.total_cmp(&base).is_gt(),
        "down" => value.total_cmp(&base).is_lt(),
        _ => value.total_cmp(&base).is_ne(),
    }
}

pub(super) fn plateaued(readings: &[String], window: u64, direction: &str) -> (String, bool) {
    let want = usize::try_from(window).unwrap_or(usize::MAX);
    if readings.len() < want || want == 0 {
        let detail = if readings.is_empty() {
            "unknown".to_owned()
        } else {
            readings.join(",")
        };
        return (detail, false);
    }
    let tail = &readings[readings.len() - want..];
    let numbers: Vec<f64> = tail
        .iter()
        .filter(|reading| is_number(reading))
        .map(|reading| number(reading))
        .collect();
    let stop = match numbers.first() {
        Some(_) if numbers.len() < 2 => false,
        Some(base) => !numbers.iter().any(|value| moved(direction, *value, *base)),
        None => true,
    };
    (tail.join(","), stop)
}
