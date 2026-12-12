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

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write;

use crate::budget::{budget_of_line, parse_budget, turn_caps_of_line};
use crate::cli::{Cli, ExecArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::lock::{self, LockOptions};
use crate::verbs::{
    VerbOutput, header_of, loop_record, next_attempt, read_snapshot, resolve_target, stamp,
};

mod meter;
mod vault;
mod watch;

use vault::{close, write_budget};
use watch::execute;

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
