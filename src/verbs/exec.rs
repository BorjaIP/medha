use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write;

use crate::budget::{Budget, budget_of_line, turn_caps_of_line, usd};
use crate::cli::{Cli, ExecArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::verbs::{
    VerbOutput, header_of, loop_record, next_attempt, read_snapshot, resolve_target, stamp,
};

mod cost;
mod meter;
mod vault;
mod watch;

use vault::{close, raw_caps, write_budget, write_optimizing};
use watch::execute;

pub(crate) use watch::Launch;

pub fn run(
    cli: &Cli,
    args: &ExecArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    run_with(cli, args, clock, env, &Launch::default()).map(|(output, _, _)| output)
}

#[derive(Clone)]
pub(crate) struct Spend {
    pub tokens: Option<u64>,
    pub calls: Option<u64>,
    pub seconds: u128,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn run_with(
    cli: &Cli,
    args: &ExecArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
    launch: &Launch,
) -> Result<(VerbOutput, i32, Option<Spend>), MedhaError> {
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
        .unwrap_or_else(|| launch.caps.clone());
    let turn_caps = turn_caps_of_line(header)
        .map_err(|err| MedhaError::Contract(format!("{slug}: {err}")))?
        .unwrap_or_default();
    let attempt = next_attempt(&doc, task);
    let carried = task
        .last_block(&BlockKind::Optimizing)
        .map(|block| block.value.clone());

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
        return Ok((
            VerbOutput {
                stdout: format!("refused: attempt {attempt} of {cap}\n"),
                stderr: String::new(),
                exit_code: 8,
            },
            1,
            None,
        ));
    }

    let (raw_tokens, raw_wall) = raw_caps(header);
    let declared = caps != Budget::default() || turn_caps != Default::default();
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
    if let Some(cap) = caps.cents {
        opened.push_str(&format!(" · usd ${}", usd::amount(cap)));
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

    if let Some(prior) = &carried {
        eprintln!("optimizing: {prior}");
    }
    let result = execute(&args.command, &log, header_len, &caps, &turn_caps, launch)?;
    let failed = result.reason.is_some() || result.code != 0;
    if failed
        && let Some(optimizing) = &args.optimizing
        && let Err(err) = write_optimizing(file, project_dir, slug, optimizing, cli, env)
    {
        stderr.push_str(&format!(
            "could not record what {slug} was optimizing for in {}: {err}\n",
            file.display()
        ));
    }
    let seconds = result.millis / 1000;
    let used_tokens = result
        .tokens
        .map_or_else(|| "unknown".to_owned(), |value| value.to_string());
    let reported_calls = result
        .calls
        .map_or_else(|| "unknown".to_owned(), |value| value.to_string());
    let used_calls = result.tokens.map_or("unknown", |_| reported_calls.as_str());
    let cost = cost::field(project_dir, result.cents, caps.cents);
    let peak = result
        .peak
        .map_or_else(|| "unknown".to_owned(), |value| value.to_string());
    let spend = Some(Spend {
        tokens: result.tokens,
        calls: result.tokens.and(result.calls),
        seconds,
    });
    let spent_line = format!(
        "spent {used_tokens} tokens, {used_calls} calls{cost}, {} turns, peak {peak}, {seconds}s",
        result.turns
    );
    if launch.dir.is_some() && result.tokens.is_none() {
        eprintln!("medha: warning: {slug}: usage unknown; the driver reported no tokens as JSON");
    }
    let line = format!("**Budget:** {spent_line} · {slug} · {now}");
    if let Some(warning) = vault::record_spend(project_dir, &options, env, &line) {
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
            "usd" => (
                usd::detail(result.cents, caps.cents.unwrap_or(0)),
                String::new(),
            ),
            "tokens" => (
                format!("{used_tokens}/{}", caps.tokens.unwrap_or(0)),
                String::new(),
            ),
            "calls" => (
                format!("{reported_calls}/{}", caps.calls.unwrap_or(0)),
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
        return Ok((
            VerbOutput {
                stdout: format!("budget: {slug} stopped on {reason} at {over}{extra}\n"),
                stderr,
                exit_code: 8,
            },
            result.code,
            spend,
        ));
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
    Ok((
        VerbOutput {
            stdout: String::new(),
            stderr,
            exit_code: 0,
        },
        result.code,
        spend,
    ))
}
