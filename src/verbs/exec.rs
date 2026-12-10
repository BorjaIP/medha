//! `medha exec`: run a command inside the budget its task declares.
//!
//! Replaces `scripts/medha-exec.sh`. The caps come from `budget::` on the task line, written
//! by a person, and are enforced here, outside the model. The vault lock is held only to write
//! the **Budget:** line, never while the command runs. A stop is `blocked`, never `review`.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::budget::{Budget, budget_of_line};
use crate::cli::{Cli, ExecArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, ENV_LOCK_TIMEOUT, LockOptions};
use crate::verbs::{
    POLL, VerbOutput, commit, io_failure, kill_tree, read_snapshot, record_loop, resolve_target,
    shell, stamp,
};

const GRACE: Duration = Duration::from_secs(5);
const CLOSE_WAIT: Duration = Duration::from_secs(60);
const USAGE: &str = "usage: medha exec <project.md> <slug> -- <command...>";

fn usage_of(node: Option<&Value>) -> Option<u64> {
    let block = node?.get("usage")?.as_object()?;
    let found: Vec<f64> = ["input_tokens", "output_tokens"]
        .iter()
        .filter_map(|key| block.get(*key)?.as_f64())
        .collect();
    (!found.is_empty()).then(|| found.iter().sum::<f64>() as u64)
}

struct Meter<'a> {
    log: &'a Path,
    offset: u64,
    pending: Vec<u8>,
    caps: &'a Budget,
    plain: u64,
    total: u64,
    by_id: HashMap<String, u64>,
    ids: HashSet<String>,
    anonymous: u64,
    saw_usage: bool,
    saw_json: bool,
    crossed: Option<&'static str>,
}

impl<'a> Meter<'a> {
    fn new(log: &'a Path, offset: u64, caps: &'a Budget) -> Self {
        Self {
            log,
            offset,
            pending: Vec::new(),
            caps,
            plain: 0,
            total: 0,
            by_id: HashMap::new(),
            ids: HashSet::new(),
            anonymous: 0,
            saw_usage: false,
            saw_json: false,
            crossed: None,
        }
    }

    fn tokens(&self) -> u64 {
        (self.plain + self.by_id.values().sum::<u64>()).max(self.total)
    }

    fn calls(&self) -> u64 {
        self.ids.len() as u64 + self.anonymous
    }

    fn tokens_text(&self) -> String {
        if self.saw_usage {
            self.tokens().to_string()
        } else {
            "unknown".to_owned()
        }
    }

    fn calls_text(&self) -> String {
        if self.saw_json {
            self.calls().to_string()
        } else {
            "unknown".to_owned()
        }
    }

    fn feed(&mut self, finishing: bool) {
        if self.crossed.is_some() {
            return;
        }
        let mut chunk = Vec::new();
        let read = File::open(self.log).and_then(|mut file| {
            file.seek(SeekFrom::Start(self.offset))?;
            file.read_to_end(&mut chunk)
        });
        if read.is_err() {
            return;
        }
        self.offset += chunk.len() as u64;
        self.pending.extend_from_slice(&chunk);
        let mut lines: Vec<Vec<u8>> = self
            .pending
            .split(|b| *b == b'\n')
            .map(<[u8]>::to_vec)
            .collect();
        self.pending = lines.pop().unwrap_or_default();
        if finishing {
            lines.push(std::mem::take(&mut self.pending));
        }
        for line in lines {
            self.take(&String::from_utf8_lossy(&line));
            if self.crossed.is_some() {
                break;
            }
        }
    }

    fn take(&mut self, line: &str) {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if !event.is_object() {
            return;
        }
        self.saw_json = true;
        if let Some(own) = usage_of(Some(&event)) {
            self.saw_usage = true;
            if event.get("type").and_then(Value::as_str) == Some("result") {
                self.total = self.total.max(own);
            } else {
                self.plain += own;
            }
        }
        let message = event.get("message");
        if let Some(value) = usage_of(message) {
            self.saw_usage = true;
            match message.and_then(|m| m.get("id")).and_then(Value::as_str) {
                Some(id) => {
                    let slot = self.by_id.entry(id.to_owned()).or_insert(0);
                    *slot = (*slot).max(value);
                }
                None => self.plain += value,
            }
        }
        if let Some(value) = usage_of(event.get("result")) {
            self.saw_usage = true;
            self.plain += value;
        }
        self.count_calls(&event);
        if self.caps.tokens.is_some_and(|cap| self.tokens() > cap) {
            self.crossed = Some("tokens");
        } else if self.caps.calls.is_some_and(|cap| self.calls() > cap) {
            self.crossed = Some("calls");
        }
    }

    fn count_calls(&mut self, node: &Value) {
        match node {
            Value::Object(map) => {
                if map.get("type").and_then(Value::as_str) == Some("tool_use") {
                    match map.get("id").and_then(Value::as_str) {
                        Some(id) => {
                            self.ids.insert(id.to_owned());
                        }
                        None => self.anonymous += 1,
                    }
                }
                map.values().for_each(|child| self.count_calls(child));
            }
            Value::Array(items) => items.iter().for_each(|child| self.count_calls(child)),
            _ => {}
        }
    }
}

/// TERM to the process group, KILL after a grace period; nothing outside the group is touched.
fn stop_group(child: &mut Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-s", "TERM", "--", &format!("-{}", child.id())])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let deadline = Instant::now() + GRACE;
        while Instant::now() < deadline && matches!(child.try_wait(), Ok(None)) {
            std::thread::sleep(POLL);
        }
    }
    kill_tree(child);
}

fn record(file: &Path, slug: &str, text: &str, status: Option<&str>) -> Result<(), MedhaError> {
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    doc.upsert_block(slug, BlockKind::Budget, text)?;
    if let Some(status) = status
        && doc.require_task(slug)?.status() != Some("done")
    {
        doc.set_status(slug, status)?;
    }
    commit(file, doc.render_bytes(), Some(&before))
}

fn opened_text(now: &str, caps: &Budget, attempt: u64) -> String {
    let mut text = format!("opened {now}");
    if let Some(raw) = &caps.raw_wall {
        text.push_str(&format!(" · wall {raw}"));
    }
    if let Some(raw) = &caps.raw_tokens {
        text.push_str(&format!(" · tokens {raw}"));
    }
    if let Some(cap) = caps.attempts {
        text.push_str(&format!(" · attempts {attempt}/{cap}"));
    }
    if let Some(cap) = caps.calls {
        text.push_str(&format!(" · calls {cap}"));
    }
    text
}

fn launch(command: &[String], log: File) -> Result<Child, MedhaError> {
    let mut process = match command {
        [line] => shell(line),
        [program, rest @ ..] => {
            let mut process = Command::new(program);
            process.args(rest);
            process
        }
        [] => return Err(MedhaError::Usage(USAGE.to_owned())),
    };
    process
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            log.try_clone()
                .map_err(|err| MedhaError::Failure(err.to_string()))?,
        ))
        .stderr(Stdio::from(log));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        process.process_group(0);
    }
    process
        .spawn()
        .map_err(|err| MedhaError::Usage(format!("cannot start {}: {err}", command[0])))
}

/// # Errors
/// The [`MedhaError`] of whichever contract the call broke.
#[allow(clippy::too_many_lines)]
pub fn run(
    cli: &Cli,
    args: &ExecArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    if args.command.is_empty() {
        return Err(MedhaError::Usage(USAGE.to_owned()));
    }
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let mut stderr = String::new();

    let guard = lock::acquire_with(project_dir, &options, env)?;
    let before = read_snapshot(file)?;
    let doc = Document::from_bytes(&before)?;
    let task = doc.find_task(slug)?.ok_or_else(|| {
        MedhaError::Failure(format!("task {slug} not found in {}", file.display()))
    })?;
    match task.status() {
        Some("in-progress") => {}
        other => {
            return Err(MedhaError::Conflict(format!(
                "{slug} is {}, not in-progress",
                other.unwrap_or("without status::")
            )));
        }
    }
    let header = doc
        .render()
        .lines()
        .nth(task.header_line)
        .unwrap_or_default();
    let declared =
        budget_of_line(header).map_err(|why| MedhaError::Contract(format!("{slug}: {why}")))?;
    let caps = declared.clone().unwrap_or_default();
    let spent: usize = task
        .blocks_of(&BlockKind::Run)
        .map(|block| block.value.matches("· back:").count())
        .sum::<usize>()
        + task.blocks_of(&BlockKind::Rejected).count();
    let attempt = spent as u64 + 1;
    if let Some(cap) = caps.attempts
        && attempt > cap
    {
        record(
            file,
            slug,
            &format!("stop attempts · {attempt}/{cap}"),
            None,
        )?;
        return Ok(VerbOutput {
            stdout: format!("refused: attempt {attempt} of {cap}\n"),
            stderr,
            exit_code: 8,
        });
    }

    let verify_dir = project_dir.join(".verify");
    std::fs::create_dir_all(&verify_dir).map_err(|err| io_failure(&verify_dir, &err))?;
    let log_path = verify_dir.join(format!("{slug}.runs.log"));
    let opened = opened_text(&stamp(clock), &caps, attempt);
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|err| io_failure(&log_path, &err))?;
    writeln!(log, "--- {opened}").map_err(|err| io_failure(&log_path, &err))?;
    let offset = log
        .metadata()
        .map_err(|err| io_failure(&log_path, &err))?
        .len();
    let attempt_line = format!("**Attempt:** {slug} · {}", &opened["opened ".len()..]);
    stderr.extend(record_loop(project_dir, &attempt_line));
    if declared.is_some() {
        record(file, slug, &opened, None)?;
    }
    drop(guard);

    let started = Instant::now();
    let mut child = launch(&args.command, log)?;
    let mut meter = Meter::new(&log_path, offset, &caps);
    let mut reason = None;
    let rc = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(1),
            Ok(None) => {}
            Err(_) => break 1,
        }
        if lock::is_interrupted() {
            stop_group(&mut child);
            return Err(MedhaError::Interrupted("interrupted".to_owned()));
        }
        meter.feed(false);
        if let Some(crossed) = meter.crossed {
            reason = Some(crossed);
        } else if caps
            .wall
            .is_some_and(|cap| started.elapsed() >= Duration::from_secs(cap))
        {
            reason = Some("wall");
        }
        if reason.is_some() {
            stop_group(&mut child);
            break 1;
        }
        std::thread::sleep(POLL);
    };
    kill_tree(&mut child);
    let seconds = started.elapsed().as_secs();
    meter.feed(true);
    let reason = reason.or(meter.crossed);
    let (tokens, calls) = (meter.tokens_text(), meter.calls_text());
    let now = stamp(clock);
    stderr.extend(record_loop(
        project_dir,
        &format!("**Budget:** spent {tokens} tokens, {calls} calls, {seconds}s · {slug} · {now}"),
    ));

    let mut close = options;
    if cli.wait.is_none() && env(ENV_LOCK_TIMEOUT).is_none_or(|value| value.is_empty()) {
        close.timeout = CLOSE_WAIT;
    }
    let write = |text: &str, status: Option<&str>| {
        let _guard = lock::acquire_with(project_dir, &close, env)?;
        record(file, slug, text, status)
    };
    if let Some(reason) = reason {
        let over = match reason {
            "tokens" => format!("{tokens}/{}", caps.tokens.unwrap_or(0)),
            "calls" => format!("{calls}/{}", caps.calls.unwrap_or(0)),
            _ => format!("{seconds}s/{}s", caps.wall.unwrap_or(0)),
        };
        if write(
            &format!("{opened} · stop {reason} · {over}"),
            Some("blocked"),
        )
        .is_err()
        {
            stderr.push_str(&format!(
                "medha: could not record the stop in {}: set {slug} to blocked by hand\n",
                file.display()
            ));
        }
        return Ok(VerbOutput {
            stdout: format!("budget: {slug} stopped on {reason} at {over}\n"),
            stderr,
            exit_code: 8,
        });
    }
    if declared.is_some()
        && write(
            &format!("{opened} · spent {tokens} tokens, {calls} calls, {seconds}s"),
            None,
        )
        .is_err()
    {
        stderr.push_str(&format!(
            "medha: could not record what {slug} spent in {}\n",
            file.display()
        ));
    }
    stderr.push_str(&format!(
        "medha exec: {slug} finished inside budget in {seconds}s (command exited {rc}, log .verify/{slug}.runs.log)\n"
    ));
    Ok(VerbOutput::new(String::new(), stderr))
}
