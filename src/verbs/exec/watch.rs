use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::budget::{Budget, TurnCaps, budget_of_line, turn_caps_of_line};
use crate::error::MedhaError;
use crate::lock;
use crate::verbs::{POLL, kill_tree, shell};

use super::{capture, meter};

const TIMED_OUT: i32 = 124;
const KILLED: i32 = 137;

type OnSpawn<'a> = &'a dyn Fn(u32) -> Result<(), MedhaError>;

#[derive(Clone, Default)]
pub(crate) struct Launch<'a> {
    pub(crate) quota: &'a [String],
    pub(crate) on_spawn: Option<OnSpawn<'a>>,
    pub(crate) caps: Budget,
    pub(crate) task_wall: Option<u64>,
    pub(crate) direct: bool,
    pub(crate) fallback: bool,
    pub(crate) dir: Option<PathBuf>,
    pub(crate) env: Vec<(String, String)>,
}

impl Launch<'_> {
    pub(super) fn budget(&self, header: &str) -> Result<(Budget, TurnCaps), String> {
        let mut caps = budget_of_line(header)?.unwrap_or_else(|| self.caps.clone());
        if let Some(limit) = self.task_wall {
            caps.wall = Some(caps.wall.unwrap_or(limit).min(limit));
        }
        Ok((caps, turn_caps_of_line(header)?.unwrap_or_default()))
    }

    pub(super) fn defer_attempt(&self) -> bool {
        self.fallback || !self.quota.is_empty()
    }
}

#[derive(Default)]
pub(super) struct Execution {
    pub(super) quota: bool,
    pub(super) cents: Option<u64>,
    pub(super) tokens: Option<u64>,
    pub(super) calls: Option<u64>,
    pub(super) turns: u64,
    pub(super) peak: Option<u64>,
    pub(super) loader: Option<String>,
    pub(super) reason: Option<&'static str>,
    pub(super) code: i32,
    pub(super) millis: u128,
}

fn pump(
    reader: &mut File,
    meter: &mut meter::Meter,
    caps: &Budget,
    turn_caps: &TurnCaps,
    pending: &mut Vec<u8>,
    flush: bool,
) {
    let mut buf = vec![0_u8; 1 << 16];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(read) => pending.extend_from_slice(&buf[..read]),
        }
    }
    let cut = match pending.iter().rposition(|byte| *byte == b'\n') {
        Some(at) if !flush => at + 1,
        _ => pending.len(),
    };
    let ready: Vec<u8> = pending.drain(..cut).collect();
    for line in ready.split(|byte| *byte == b'\n') {
        if meter.crossed.is_some() {
            break;
        }
        if !line.is_empty() {
            meter.feed(&String::from_utf8_lossy(line), caps, turn_caps);
        }
    }
}

struct Driver(std::process::Child);

impl Drop for Driver {
    fn drop(&mut self) {
        kill_tree(&mut self.0);
    }
}

pub(super) fn execute(
    command: &[String],
    log: &Path,
    offset: u64,
    caps: &Budget,
    turn_caps: &TurnCaps,
    launch: &Launch,
) -> Result<Execution, MedhaError> {
    let io = |err: std::io::Error| MedhaError::Failure(err.to_string());
    let (handle, mut reader) = capture::open(log, offset, launch.quota)
        .map_err(|err| MedhaError::Failure(format!("{}: {err}", log.display())))?;
    let mut process = if command.len() == 1 && !launch.direct {
        shell(&command[0])
    } else {
        let mut direct = Command::new(&command[0]);
        direct.args(&command[1..]);
        direct
    };
    if let Some(dir) = &launch.dir {
        process.current_dir(dir);
    }
    process
        .envs(launch.env.iter().cloned())
        .stdin(Stdio::null())
        .stdout(Stdio::from(handle.try_clone().map_err(io)?))
        .stderr(Stdio::from(handle));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        process.process_group(0);
    }
    let started = Instant::now();
    let child = match process.spawn() {
        Ok(child) => child,
        Err(_) if launch.fallback => {
            return Ok(Execution {
                quota: true,
                ..Execution::default()
            });
        }
        Err(err) => {
            return Err(MedhaError::Failure(format!(
                "cannot start the command: {err}"
            )));
        }
    };
    let mut driver = Driver(child);
    let child = &mut driver.0;
    if let Some(record) = launch.on_spawn
        && let Err(err) = record(child.id())
    {
        return Err(err);
    }
    let wall_reason = if launch.task_wall.is_some() {
        "deadline"
    } else {
        "wall"
    };
    let deadline = caps.wall.map(|secs| started + Duration::from_secs(secs));

    let mut meter = meter::Meter::default();
    let mut pending: Vec<u8> = Vec::new();
    let mut reason = None;
    let mut code = None;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            code = Some(status.code().unwrap_or(1));
            break;
        }
        if lock::is_interrupted() {
            return Err(MedhaError::Interrupted(
                "interrupted; the command was killed".to_owned(),
            ));
        }
        if deadline.is_some_and(|at| Instant::now() >= at) {
            reason = Some(wall_reason);
            code = Some(TIMED_OUT);
            break;
        }
        pump(
            &mut reader,
            &mut meter,
            caps,
            turn_caps,
            &mut pending,
            false,
        );
        if let Some(crossed) = meter.crossed {
            reason = Some(crossed);
            break;
        }
        std::thread::sleep(POLL);
    }
    drop(driver);
    pump(&mut reader, &mut meter, caps, turn_caps, &mut pending, true);

    let millis = started.elapsed().as_millis();
    let code = code.unwrap_or(1);
    if reason.is_none()
        && let Some(cap) = caps.wall
        && millis >= u128::from(cap) * 1000
        && (code == TIMED_OUT || code == KILLED)
    {
        reason = Some(wall_reason);
    }
    let reason = reason
        .or(meter.crossed)
        .or_else(|| (meter.cents? >= caps.cents?).then_some("usd"));
    let quota = capture::finish(
        log,
        &mut reader,
        launch.quota,
        code != 0 && reason.is_none(),
    )
    .map_err(io)?;
    Ok(Execution {
        quota,
        cents: meter.cents,
        tokens: meter.saw_usage.then(|| meter.tokens()),
        calls: meter.saw_json.then(|| meter.calls()),
        turns: meter.turns,
        peak: meter.peak,
        loader: meter.loader(),
        reason,
        code,
        millis,
    })
}
