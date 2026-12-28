use std::ffi::OsString;
use std::path::Path;

use crate::cli::{Cli, LoopArgs};
use crate::error::{LoopStop, MedhaError};
use crate::lock;
use crate::verbs::{VerbOutput, commit, read_snapshot};

use super::contract::contract;
use super::format::{delta_of, digits, is_number};
use super::iter;
use super::log::{current_round, read_log, round_wall, status};
use super::measure::{
    append_log, bump_round, failing_count, head_sha, measure, run_kpi, run_suite, suite_command,
};
use super::plan;
use super::stop_line;
use super::usage;
use super::world::World;

const STALL_NOTE: &str = " · 2 rounds without shrinking";

#[allow(clippy::too_many_lines)]
pub(super) fn dispatch(
    world: &World,
    command: &str,
    operand: Option<&str>,
    args: &LoopArgs,
    cli: &Cli,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let mut stderr = String::new();
    let stdout = match command {
        "kpi" => {
            let value = run_kpi(world, stop_line::stop_timeout(env), &mut stderr)?;
            let mut previous = String::new();
            if world.contract.round >= 1
                && let Some(logged) = read_log(&world.log, world.contract.round)
            {
                previous = if !logged.end_kpi.is_empty() {
                    logged.end_kpi.clone()
                } else if !logged.previous.is_empty() {
                    logged.previous.clone()
                } else {
                    logged.start_kpi.clone()
                };
            }
            format!(
                "{value} {} {}\n",
                world.contract.direction,
                delta_of(&value, &previous)
            )
        }
        "round-start" | "board-start" => {
            let cap = stop_line::stop_timeout(env);
            let value = run_kpi(world, cap, &mut stderr)?;
            let dir = world.run_dir();
            let suite = suite_command(world)?;
            stderr.push_str(&format!(
                "medha: running the baseline in {}: {suite}\n",
                dir.display()
            ));
            let baseline = run_suite(&dir, &suite, cap, None)?;
            let options = world.options(cli, env)?;
            let guard = lock::acquire_with(&world.dir, &options, env)?;
            let before = read_snapshot(&world.loop_md)?;
            let text = String::from_utf8_lossy(&before);
            let current = contract(&world.loop_md, &text)?.round;
            if command == "board-start" && current != world.contract.round {
                return Err(MedhaError::Contract(
                    "the loop round changed before start".into(),
                ));
            }
            let round = current + 1;
            let after = bump_round(&text, round);
            commit(&world.loop_md, after.as_bytes(), Some(&before))?;
            if let Some(dir) = world.log.parent() {
                std::fs::create_dir_all(dir).map_err(|err| {
                    MedhaError::Usage(format!("cannot create {}: {err}", dir.display()))
                })?;
            }
            append_log(
                &world.log,
                &format!(
                    "**Round:** {round} · started {now} · kpi {value}\n\
                     **Round-baseline:** {round} · exit {baseline}\n"
                ),
            )?;
            drop(guard);
            format!("round {round} started · kpi {value} · baseline exit {baseline}\n")
        }
        "round-end" => {
            let given = args.kpi.as_deref().ok_or_else(usage)?;
            if !is_number(given) {
                return Err(MedhaError::Usage(format!(
                    "--kpi takes one number, got \"{given}\""
                )));
            }
            let failing = match args.failing.as_deref() {
                None => None,
                Some(text) => {
                    if text.is_empty() || text.len() > 9 || !digits(text) {
                        return Err(MedhaError::Usage(format!(
                            "--failing takes a count, got \"{text}\""
                        )));
                    }
                    Some(text.parse::<u64>().map_err(|_| usage())?)
                }
            };
            let logged = current_round(world)?;
            if !logged.end.is_empty() {
                return Err(MedhaError::Usage(format!(
                    "round {} already ended",
                    world.contract.round
                )));
            }
            let count = match failing {
                Some(count) => count,
                None => {
                    let dir = world.run_dir();
                    if !dir.is_dir() {
                        return Err(MedhaError::Contract(format!(
                            "the suite would run in {}, which does not exist",
                            dir.display()
                        )));
                    }
                    if let Some(parent) = world.log.parent() {
                        std::fs::create_dir_all(parent).map_err(|err| {
                            MedhaError::Usage(format!("cannot create {}: {err}", parent.display()))
                        })?;
                    }
                    let log = world
                        .log
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join(format!("loop-suite-{}.log", world.contract.round));
                    let suite = suite_command(world)?;
                    stderr.push_str(&format!(
                        "medha: running the suite in {}: {suite}\n",
                        dir.display()
                    ));
                    let code = run_suite(&dir, &suite, stop_line::stop_timeout(env), Some(&log))?;
                    failing_count(&log, code)?
                }
            };
            let options = world.options(cli, env)?;
            let guard = lock::acquire_with(&world.dir, &options, env)?;
            let logged = current_round(world)?;
            if !logged.end.is_empty() {
                return Err(MedhaError::Usage(format!(
                    "round {} already ended",
                    world.contract.round
                )));
            }
            let previous = if logged.previous.is_empty() {
                logged.start_kpi.clone()
            } else {
                logged.previous.clone()
            };
            let delta = delta_of(given, &previous);
            let sha = head_sha(&world.run_dir());
            append_log(
                &world.log,
                &format!(
                    "**Round:** {} · failing {count} · sha {sha}\n\
                     **Round-end:** {} · ended {now} · kpi {given} · delta {delta}\n",
                    world.contract.round, world.contract.round
                ),
            )?;
            drop(guard);
            format!(
                "round {} ended · kpi {given} · delta {delta}\n",
                world.contract.round
            )
        }
        "iter-end" => {
            let (iteration, reading, outcome) = iter::iter_end(world, cli, now, env, &mut stderr)?;
            format!("iter {iteration} · kpi {reading} · {outcome}\n")
        }
        "status" => {
            if !world.log.is_file() {
                "no round has been started\n".to_owned()
            } else {
                status(&world.log)
            }
        }
        "contract" => {
            let mut out = format!(
                "kpi {} --direction {}\n",
                world.contract.kpi, world.contract.direction
            );
            for boundary in &world.contract.boundaries {
                out.push_str(&format!(
                    "boundary: {} enforcement: {}\n",
                    boundary.text, boundary.enforcement
                ));
            }
            out.push_str(&world.contract.night.declared());
            out
        }
        "check" => {
            if let Some((reason, detail)) = check(world, now, env, &mut stderr)? {
                let note = if reason == LoopStop::Stall {
                    STALL_NOTE
                } else {
                    ""
                };
                return Ok(VerbOutput {
                    stdout: format!("stop {} · {detail}{note}\n", reason.as_str()),
                    stderr,
                    exit_code: u8::try_from(reason.code()).unwrap_or(1),
                });
            }
            "go\n".to_owned()
        }
        "stop" => {
            let condition = operand.unwrap_or_default();
            let Some(reason) = LoopStop::ALL
                .iter()
                .find(|reason| reason.as_str() == condition)
                .copied()
            else {
                return Err(MedhaError::Usage(format!(
                    "unknown condition \"{condition}\" (one of: {})",
                    LoopStop::ALL
                        .iter()
                        .map(|reason| reason.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                )));
            };
            let options = world.options(cli, env)?;
            let guard = lock::acquire_with(&world.dir, &options, env)?;
            let logged = current_round(world)?;
            let wall = round_wall(&logged, now)?;
            let cap = stop_line::stop_timeout(env);
            let (detail, _) = measure(reason, &logged, wall, &world.contract, cap, &mut stderr);
            let before = read_snapshot(&world.loop_md)?;
            let mut after = before.clone();
            if !after.ends_with(b"\n") {
                after.push(b'\n');
            }
            after.extend_from_slice(
                format!("\n**Stop:** {} · {now} · {detail}\n", reason.as_str()).as_bytes(),
            );
            commit(&world.loop_md, &after, Some(&before))?;
            drop(guard);
            format!("stopped: {} · {detail}\n", reason.as_str())
        }
        "plan-stamp" => plan::stamp(world, operand.unwrap_or_default(), cli, now, env)?,
        "plan-verify" => plan::verify(world, operand.unwrap_or_default())?,
        _ => return Err(usage()),
    };
    Ok(VerbOutput {
        stdout,
        stderr,
        exit_code: 0,
    })
}

pub(super) fn check(
    world: &World,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
    stderr: &mut String,
) -> Result<Option<(LoopStop, String)>, MedhaError> {
    let logged = current_round(world)?;
    let wall = round_wall(&logged, now)?;
    let cap = stop_line::stop_timeout(env);
    if let (Some(tree), Some(line)) = (&world.tree, &world.contract.stop)
        && stop_line::goal_in(line, Some(tree), cap, stderr)
    {
        return Ok(Some((LoopStop::Goal, line.clone())));
    }
    for reason in LoopStop::ALL {
        if reason == LoopStop::Goal && world.tree.is_some() {
            continue;
        }
        let (detail, stop) = measure(reason, &logged, wall, &world.contract, cap, stderr);
        if stop {
            return Ok(Some((reason, detail)));
        }
    }
    Ok(None)
}
