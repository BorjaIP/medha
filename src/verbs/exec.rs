//! `medha exec`: run a command inside the budget its task declares.
//!
//! The caps come from `budget::`, `turns::` and `maxturn::` on the task line and are
//! enforced here, outside the model: a budget written in a prompt is a request. The wall cap
//! is a deadline this process watches, the token and call caps are metered from the JSON the
//! command prints, and so are the turns and the context each turn loads. The attempts cap is
//! what the **Run:** and **Rejected:** lines say was already spent.
//!
//! The vault lock is held only to write the `**Budget:**` line, never while the command runs.
//! A stop sets `status::blocked`, never `review`; finishing inside budget touches nothing,
//! because that is what `verify` decides.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::budget::{Budget, TurnCaps, budget_of_line, parse_budget, turn_caps_of_line};
use crate::cli::{Cli, ExecArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::verbs::log::clean_text;
use crate::verbs::{
    POLL, VerbOutput, commit, header_of, kill_tree, loop_record, next_attempt, read_snapshot,
    resolve_target, shell, stamp,
};

/// The command is over, so waiting longer for a busy vault costs nothing.
const CLOSE_LOCK_SECS: u64 = 60;
/// What `timeout` exits with, and what `-k` leaves behind.
const TIMED_OUT: i32 = 124;
const KILLED: i32 = 137;

/// The sum of `usage.input_tokens` and `usage.output_tokens`, when the node has one.
fn usage_of(node: &serde_json::Value) -> Option<u64> {
    let block = node.get("usage")?;
    let mut sum = 0.0_f64;
    let mut found = false;
    for key in ["input_tokens", "output_tokens"] {
        if let Some(value) = block.get(key).and_then(serde_json::Value::as_f64) {
            sum += value;
            found = true;
        }
    }
    found.then_some(sum as u64)
}

/// The context one turn loaded: the input side of its usage, the cached prefix included.
fn load_of(usage: &serde_json::Value) -> Option<u64> {
    let mut sum = 0.0_f64;
    let mut found = false;
    for key in [
        "input_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
    ] {
        if let Some(value) = usage.get(key).and_then(serde_json::Value::as_f64) {
            sum += value;
            found = true;
        }
    }
    found.then_some(sum as u64)
}

/// The tool a turn loaded its context with, as the stream names it: `Read path/to/file`.
/// The label is model-controlled, so newlines and control characters are flattened before it
/// can reach the board line.
fn tool_label(map: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    let name = map.get("name").and_then(serde_json::Value::as_str)?;
    let input = map.get("input");
    for key in [
        "file_path",
        "notebook_path",
        "path",
        "pattern",
        "command",
        "url",
    ] {
        if let Some(value) = input
            .and_then(|input| input.get(key))
            .and_then(serde_json::Value::as_str)
        {
            return Some(clean_text(&format!("{name} {value}")));
        }
    }
    Some(clean_text(name))
}

/// What the command reported: one `message.id` counted once, a `result` event as the total
/// of the run rather than one more turn, and every `tool_use` node as a call.
#[derive(Debug, Default)]
struct Meter {
    plain: u64,
    by_id: HashMap<String, u64>,
    total: u64,
    ids: HashSet<String>,
    anonymous: u64,
    turns: u64,
    turn_seq: HashMap<String, u64>,
    current_seq: u64,
    peak: Option<u64>,
    peak_seq: Option<u64>,
    turn_tools: HashMap<u64, String>,
    saw_usage: bool,
    saw_json: bool,
    crossed: Option<&'static str>,
}

impl Meter {
    fn tokens(&self) -> u64 {
        (self.plain + self.by_id.values().sum::<u64>()).max(self.total)
    }

    fn calls(&self) -> u64 {
        self.ids.len() as u64 + self.anonymous
    }

    /// One turn per assistant message: the same `message.id` seen again is the same turn.
    /// Every turn keeps its own last tool, so a later turn can never become the loader.
    fn turn(&mut self, id: Option<&str>, load: Option<u64>) {
        let seq = match id {
            Some(id) => match self.turn_seq.get(id) {
                Some(seq) => *seq,
                None => {
                    self.turns += 1;
                    self.turn_seq.insert(id.to_owned(), self.turns);
                    self.turns
                }
            },
            None => {
                self.turns += 1;
                self.turns
            }
        };
        self.current_seq = seq;
        if let Some(load) = load
            && self.peak.is_none_or(|peak| load > peak)
        {
            self.peak = Some(load);
            self.peak_seq = Some(seq);
        }
    }

    /// The last tool seen in the turn that set the peak, and nothing when that turn has none.
    fn loader(&self) -> Option<String> {
        self.peak_seq
            .and_then(|seq| self.turn_tools.get(&seq).cloned())
    }

    fn feed(&mut self, line: &str, caps: &Budget, turn_caps: &TurnCaps) {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
            return;
        };
        if !event.is_object() {
            return;
        }
        self.saw_json = true;
        if let Some(own) = usage_of(&event) {
            self.saw_usage = true;
            if event.get("type").and_then(serde_json::Value::as_str) == Some("result") {
                self.total = self.total.max(own);
            } else {
                self.plain += own;
                if event.get("message").is_none() {
                    self.turn(None, event.get("usage").and_then(load_of));
                }
            }
        }
        if let Some(message) = event.get("message")
            && message.is_object()
        {
            let id = message.get("id").and_then(serde_json::Value::as_str);
            if let Some(value) = usage_of(message) {
                self.saw_usage = true;
                match id {
                    Some(id) => {
                        let slot = self.by_id.entry(id.to_owned()).or_insert(0);
                        *slot = (*slot).max(value);
                    }
                    None => self.plain += value,
                }
            }
            let assistant = event.get("type").and_then(serde_json::Value::as_str)
                == Some("assistant")
                || message.get("role").and_then(serde_json::Value::as_str) == Some("assistant")
                || message.get("usage").is_some();
            if assistant {
                self.turn(id, message.get("usage").and_then(load_of));
            }
        }
        if let Some(value) = event.get("result").and_then(usage_of) {
            self.saw_usage = true;
            self.plain += value;
        }
        let mut stack = vec![&event];
        while let Some(node) = stack.pop() {
            match node {
                serde_json::Value::Object(map) => {
                    if map.get("type").and_then(serde_json::Value::as_str) == Some("tool_use") {
                        match map.get("id").and_then(serde_json::Value::as_str) {
                            Some(id) => {
                                self.ids.insert(id.to_owned());
                            }
                            None => self.anonymous += 1,
                        }
                        if let Some(label) = tool_label(map) {
                            self.turn_tools.insert(self.current_seq, label);
                        }
                    }
                    stack.extend(map.values());
                }
                serde_json::Value::Array(items) => stack.extend(items.iter()),
                _ => {}
            }
        }
        if turn_caps.turns.is_some_and(|cap| self.turns > cap) {
            self.crossed = Some("turns");
        } else if turn_caps
            .size
            .zip(self.peak)
            .is_some_and(|(cap, peak)| peak > cap)
        {
            self.crossed = Some("turn-size");
        } else if caps.tokens.is_some_and(|cap| self.tokens() > cap) {
            self.crossed = Some("tokens");
        } else if caps.calls.is_some_and(|cap| self.calls() > cap) {
            self.crossed = Some("calls");
        }
    }
}

/// The caps as the person wrote them: the **Budget:** line quotes wall and tokens back.
fn raw_caps(line: &str) -> (Option<String>, Option<String>) {
    let (mut tokens, mut wall) = (None, None);
    for value in line
        .split([' ', '\t', '\r'])
        .filter_map(|token| token.strip_prefix("budget::"))
    {
        for item in value.split(',') {
            if let Ok(budget) = parse_budget(item) {
                if budget.tokens.is_some() {
                    tokens = Some(item.to_owned());
                }
                if budget.wall.is_some() {
                    wall = Some(item.to_owned());
                }
            }
        }
    }
    (tokens, wall)
}

/// How the command ended, and what it reported.
struct Execution {
    tokens: Option<u64>,
    calls: Option<u64>,
    turns: u64,
    peak: Option<u64>,
    loader: Option<String>,
    reason: Option<&'static str>,
    code: i32,
    millis: u128,
}

/// Read what the command appended to `log` since the last call, metering whole lines.
fn pump(
    reader: &mut File,
    meter: &mut Meter,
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

/// Run `command` with both streams appended to `log` from `offset`, and kill what is left of
/// its process group when it ends or a cap stops it.
fn execute(
    command: &[String],
    log: &Path,
    offset: u64,
    caps: &Budget,
    turn_caps: &TurnCaps,
) -> Result<Execution, MedhaError> {
    let io = |err: std::io::Error| MedhaError::Failure(err.to_string());
    let handle = OpenOptions::new()
        .append(true)
        .open(log)
        .map_err(|err| MedhaError::Failure(format!("{}: {err}", log.display())))?;
    let mut process = if command.len() == 1 {
        shell(&command[0])
    } else {
        let mut direct = Command::new(&command[0]);
        direct.args(&command[1..]);
        direct
    };
    process
        .stdin(Stdio::null())
        .stdout(Stdio::from(handle.try_clone().map_err(io)?))
        .stderr(Stdio::from(handle));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        process.process_group(0);
    }
    let started = Instant::now();
    let mut child = process
        .spawn()
        .map_err(|err| MedhaError::Failure(format!("cannot start the command: {err}")))?;
    let deadline = caps.wall.map(|secs| started + Duration::from_secs(secs));

    let mut reader = File::open(log).map_err(|err| MedhaError::Failure(err.to_string()))?;
    reader.seek(SeekFrom::Start(offset)).map_err(io)?;
    let mut meter = Meter::default();
    let mut pending: Vec<u8> = Vec::new();
    let mut reason = None;
    let mut code = None;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            code = Some(status.code().unwrap_or(1));
            break;
        }
        if lock::is_interrupted() {
            kill_tree(&mut child);
            return Err(MedhaError::Interrupted(
                "interrupted; the command was killed".to_owned(),
            ));
        }
        if deadline.is_some_and(|at| Instant::now() >= at) {
            kill_tree(&mut child);
            reason = Some("wall");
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
            kill_tree(&mut child);
            reason = Some(crossed);
            break;
        }
        std::thread::sleep(POLL);
    }
    kill_tree(&mut child);
    pump(&mut reader, &mut meter, caps, turn_caps, &mut pending, true);

    let millis = started.elapsed().as_millis();
    let code = code.unwrap_or_else(|| {
        child
            .try_wait()
            .ok()
            .flatten()
            .and_then(|status| status.code())
            .unwrap_or(1)
    });
    if reason.is_none()
        && let Some(cap) = caps.wall
        && millis >= u128::from(cap) * 1000
        && (code == TIMED_OUT || code == KILLED)
    {
        reason = Some("wall");
    }
    let reason = reason.or(meter.crossed);
    Ok(Execution {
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

/// Replace the task's **Budget:** line and, for a stop, move it to `blocked`.
fn write_budget(
    file: &Path,
    before: &[u8],
    slug: &str,
    value: &str,
    blocked: bool,
) -> Result<(), MedhaError> {
    let mut doc = Document::from_bytes(before)?;
    doc.upsert_block(slug, BlockKind::Budget, value)?;
    if blocked && doc.require_task(slug)?.status() != Some("done") {
        doc.set_status(slug, "blocked")?;
    }
    commit(file, doc.render_bytes(), Some(before))
}

/// Take the lock again, read the file as it is now, and write the Budget line: a note edited
/// while the command ran keeps that edit.
fn close(
    file: &Path,
    project_dir: &Path,
    slug: &str,
    value: &str,
    blocked: bool,
    cli: &Cli,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), MedhaError> {
    let mut options = LockOptions::from_env(env, cli.wait.as_deref())?;
    if cli.wait.is_none() && env(lock::ENV_LOCK_TIMEOUT).is_none() {
        options.timeout = Duration::from_secs(CLOSE_LOCK_SECS);
    }
    let _guard = lock::acquire_with(project_dir, &options, env)?;
    let before = read_snapshot(file)?;
    write_budget(file, &before, slug, value, blocked)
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
        return Err(MedhaError::Usage(
            "usage: medha exec <project.md> <slug> -- <command...>".to_owned(),
        ));
    }
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let now = stamp(clock);

    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let guard = lock::acquire_with(project_dir, &options, env)?;
    let before = read_snapshot(file)?;
    let doc = Document::from_bytes(&before)?;
    let task = doc.find_task(slug)?.ok_or_else(|| {
        MedhaError::Failure(format!("task {slug} not found in {}", file.display()))
    })?;
    let header = header_of(&doc, task);
    let status = task.status().unwrap_or("");
    if status != "in-progress" {
        let what = if status.is_empty() {
            "without status::"
        } else {
            status
        };
        return Err(MedhaError::Conflict(format!(
            "{slug} is {what}, not in-progress"
        )));
    }
    let caps = budget_of_line(header)
        .map_err(|err| MedhaError::Contract(format!("{slug}: {err}")))?
        .unwrap_or_default();
    let turn_caps = turn_caps_of_line(header)
        .map_err(|err| MedhaError::Contract(format!("{slug}: {err}")))?
        .unwrap_or_default();
    let attempt = next_attempt(&doc, task);

    if let Some(cap) = caps.attempts
        && attempt > cap
    {
        write_budget(
            file,
            &before,
            slug,
            &format!("stop attempts · {attempt}/{cap}"),
            false,
        )?;
        return Ok(VerbOutput {
            stdout: format!("refused: attempt {attempt} of {cap}\n"),
            stderr: String::new(),
            exit_code: 8,
        });
    }

    let (raw_tokens, raw_wall) = raw_caps(header);
    let declared = caps.tokens.is_some()
        || caps.wall.is_some()
        || caps.attempts.is_some()
        || caps.calls.is_some()
        || turn_caps.turns.is_some()
        || turn_caps.size.is_some();
    let mut opened = format!("opened {now}");
    if let Some(raw) = &raw_wall {
        opened.push_str(&format!(" · wall {raw}"));
    }
    if let Some(raw) = &raw_tokens {
        opened.push_str(&format!(" · tokens {raw}"));
    }
    if let Some(cap) = caps.attempts {
        opened.push_str(&format!(" · attempts {attempt}/{cap}"));
    }
    if let Some(cap) = caps.calls {
        opened.push_str(&format!(" · calls {cap}"));
    }
    if let Some(raw) = &turn_caps.raw_turns {
        opened.push_str(&format!(" · turns {raw}"));
    }
    if let Some(raw) = &turn_caps.raw_size {
        opened.push_str(&format!(" · maxturn {raw}"));
    }

    let verify_dir = project_dir.join(".verify");
    std::fs::create_dir_all(&verify_dir).map_err(|err| {
        MedhaError::Usage(format!("cannot create {}: {err}", verify_dir.display()))
    })?;
    let log = verify_dir.join(format!("{slug}.runs.log"));
    let mut stderr = String::new();
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(&log)
        .and_then(|mut handle| handle.write_all(format!("--- {opened}\n").as_bytes()))
        .map_err(|err| MedhaError::Usage(format!("cannot write {}: {err}", log.display())))?;
    let header_len = std::fs::metadata(&log).map(|meta| meta.len()).unwrap_or(0);
    if let Some(warning) = loop_record(
        project_dir,
        &format!("**Attempt:** {slug} · {}", &opened[7..]),
    ) {
        stderr.push_str(&warning);
    }
    if declared {
        write_budget(file, &before, slug, &opened, false)
            .map_err(|err| MedhaError::Usage(format!("cannot write {}: {err}", file.display())))?;
    }
    drop(guard);

    let result = execute(&args.command, &log, header_len, &caps, &turn_caps)?;
    let seconds = result.millis / 1000;
    let used_tokens = result
        .tokens
        .map_or_else(|| "unknown".to_owned(), |value| value.to_string());
    let used_calls = result
        .calls
        .map_or_else(|| "unknown".to_owned(), |value| value.to_string());
    let spent_line = format!("spent {used_tokens} tokens, {used_calls} calls, {seconds}s");
    if let Some(warning) = loop_record(
        project_dir,
        &format!("**Budget:** {spent_line} · {slug} · {now}"),
    ) {
        stderr.push_str(&warning);
    }

    if let Some(reason) = result.reason {
        let (over, extra) = match reason {
            "turns" => {
                let cap = turn_caps.turns.unwrap_or(0);
                (
                    format!("{}/{cap}", result.turns),
                    format!(" · range 1-{cap}"),
                )
            }
            "turn-size" => {
                let cap = turn_caps.size.unwrap_or(0);
                let loaded = result.peak.unwrap_or(0);
                let named = result
                    .loader
                    .as_ref()
                    .map_or_else(String::new, |loader| format!(" · loaded by {loader}"));
                (format!("{loaded}/{cap}"), named)
            }
            "tokens" => (
                format!("{used_tokens}/{}", caps.tokens.unwrap_or(0)),
                String::new(),
            ),
            "calls" => (
                format!("{used_calls}/{}", caps.calls.unwrap_or(0)),
                String::new(),
            ),
            _ => (
                format!("{seconds}s/{}s", caps.wall.unwrap_or(0)),
                String::new(),
            ),
        };
        if close(
            file,
            project_dir,
            slug,
            &format!("{opened} · stop {reason} · {over}{extra}"),
            true,
            cli,
            env,
        )
        .is_err()
        {
            stderr.push_str(&format!(
                "could not record the stop in {}: set {slug} to blocked by hand\n",
                file.display()
            ));
        }
        return Ok(VerbOutput {
            stdout: format!("budget: {slug} stopped on {reason} at {over}{extra}\n"),
            stderr,
            exit_code: 8,
        });
    }

    if declared
        && close(
            file,
            project_dir,
            slug,
            &format!("{opened} · {spent_line}"),
            false,
            cli,
            env,
        )
        .is_err()
    {
        stderr.push_str(&format!(
            "could not record what {slug} spent in {}\n",
            file.display()
        ));
    }
    stderr.push_str(&format!(
        "{slug} finished inside budget in {seconds}s (command exited {}, log .verify/{slug}.runs.log)\n",
        result.code
    ));
    Ok(VerbOutput {
        stdout: String::new(),
        stderr,
        exit_code: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const READ: &str = r#"{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":2400},"content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/repo/src/lib.rs"}}]}}"#;
    const GREP: &str = r#"{"type":"assistant","message":{"id":"m2","usage":{"input_tokens":100},"content":[{"type":"tool_use","id":"t2","name":"Grep","input":{"pattern":"fn main"}}]}}"#;
    const HEAVY: &str =
        r#"{"type":"assistant","message":{"id":"m3","usage":{"input_tokens":2400}}}"#;
    const BARE_ONE: &str = r#"{"type":"assistant","message":{"id":"m4","content":[]}}"#;
    const BARE_TWO: &str = r#"{"type":"assistant","message":{"id":"m5","content":[]}}"#;

    fn metered(lines: &[&str]) -> Meter {
        let mut meter = Meter::default();
        let caps = Budget::default();
        let turn_caps = TurnCaps {
            size: Some(1000),
            ..TurnCaps::default()
        };
        for line in lines {
            meter.feed(line, &caps, &turn_caps);
        }
        meter
    }

    #[test]
    fn a_later_turn_never_becomes_the_loader() {
        let meter = metered(&[READ, GREP]);
        assert_eq!(meter.loader().as_deref(), Some("Read /repo/src/lib.rs"));
    }

    #[test]
    fn a_peak_turn_without_a_tool_names_nobody() {
        let meter = metered(&[GREP, HEAVY]);
        assert_eq!(meter.loader(), None);
    }

    #[test]
    fn an_assistant_message_without_usage_is_still_a_turn() {
        let meter = metered(&[BARE_ONE, BARE_TWO]);
        assert_eq!(meter.turns, 2);
    }

    #[test]
    fn the_loader_label_cannot_break_the_budget_line() {
        let mut map = serde_json::Map::new();
        map.insert("name".to_owned(), serde_json::json!("Bash"));
        map.insert(
            "input".to_owned(),
            serde_json::json!({"command": "echo one\necho two\u{7}"}),
        );
        let label = tool_label(&map).unwrap_or_default();
        assert!(!label.contains('\n'), "{label:?}");
        assert!(!label.contains('\u{7}'), "{label:?}");
        assert_eq!(label, "Bash echo one echo two");
    }
}
