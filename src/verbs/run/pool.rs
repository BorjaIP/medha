use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc;
use std::time::Instant;

use super::admit::{Admission, Plan};
use super::fault::block_task;
use super::select::Pick;
use super::{
    Ctx, MedhaError, Mode, Stop, VerbOutput, Verdict, digest, dir_of, lock, record, stamp, work,
};

fn panic_verdict(ctx: &Ctx, pick: &Pick) -> Verdict {
    let reason = "internal worker failure";
    match block_task(ctx, pick, reason) {
        Ok(()) => Verdict::Blocked(reason.into()),
        Err(err) => Verdict::Stuck(format!("{reason}: {err}")),
    }
}

fn detail(verdict: &Verdict) -> String {
    let reason = match verdict {
        Verdict::Blocked(reason) => reason.as_str(),
        Verdict::Skipped(reason) => reason.trim_start_matches("skipped: "),
        Verdict::Interrupted(state) if state.starts_with("blocked:") => {
            state.trim_start_matches("blocked:").trim()
        }
        _ => return String::new(),
    };
    let text: String = reason.chars().take(160).collect();
    format!(": {}", text.replace(['\r', '\n'], " "))
}

fn completed(
    ctx: &Ctx,
    file: &Path,
    slug: &str,
    verdict: &Verdict,
    seconds: u64,
    stderr: &mut String,
) -> Result<(), MedhaError> {
    let (name, terminal) = match verdict {
        Verdict::Review(trace) => ("review", Some(("reviewed", trace))),
        Verdict::Blocked(reason) => ("blocked", Some(("blocked", reason))),
        Verdict::Skipped(_) => ("skipped", None),
        Verdict::Paused(_) => ("paused", None),
        Verdict::Interrupted(state) if state.starts_with("blocked:") => {
            ("blocked", Some(("blocked", state)))
        }
        Verdict::Interrupted(_) => ("interrupted", None),
        Verdict::Stuck(_) => ("block-failed", None),
        Verdict::NoSlot => ("review-cap", None),
    };
    let _ = writeln!(
        std::io::stdout().lock(),
        "{slug}: {name}{} ({seconds}s)",
        detail(verdict)
    );
    if let Some((phase, detail)) = terminal {
        let now = stamp(ctx.clock);
        ctx.journal.phase(slug, phase, 0, "", &now, ctx.env)?;
        stderr.push_str(&record(
            ctx.cli,
            &dir_of(file),
            &now,
            (name, slug, &format!("run {} · {detail}", ctx.run_id)),
            ctx.env,
        ));
    }
    Ok(())
}

pub(super) fn run(
    ctx: &mut Ctx,
    file: &Path,
    mut stderr: String,
    max_fails: usize,
) -> Result<VerbOutput, MedhaError> {
    let (send, receive) = mpsc::channel();
    let mut plan = Plan::new(ctx);
    let mut round = super::round::Round::new(ctx, &dir_of(file))?;
    let mut failures = ctx.journal.failures;
    let mut spend = Vec::new();
    let mut stop = None;
    let mut error = None;
    std::thread::scope(|scope| {
        loop {
            if stop.is_none() && error.is_none() {
                match plan.next(ctx, file, failures.stop(max_fails), round.due()) {
                    Ok(Admission::Round) => {
                        match round.before(&mut stderr) {
                            Ok(reason) => stop = reason,
                            Err(err) => error = Some(err),
                        }
                        continue;
                    }
                    Ok(Admission::Launch(pick, mode, slot)) => {
                        let send = send.clone();
                        let mut local = ctx.clone();
                        scope.spawn(move || {
                            let started = Instant::now();
                            let result =
                                catch_unwind(AssertUnwindSafe(|| work(&mut local, &pick, mode)));
                            let _ = send.send((
                                slot,
                                pick,
                                result,
                                local.spend,
                                started.elapsed().as_secs(),
                            ));
                        });
                        continue;
                    }
                    Ok(Admission::Stop(reason)) => stop = Some(reason),
                    Ok(Admission::Wait) => {}
                    Err(err) => error = Some(err),
                }
            }
            if plan.idle() {
                break;
            }
            let Ok((slot, pick, result, usage, seconds)) = receive.recv() else {
                return Err(MedhaError::Failure("task channel closed".into()));
            };
            spend.extend(usage);
            let (verdict, warning) =
                result.unwrap_or_else(|_| (panic_verdict(ctx, &pick), String::new()));
            stderr.push_str(&warning);
            match &verdict {
                Verdict::Blocked(_) => failures.record("blocked"),
                Verdict::Review(_) => failures.record("reviewed"),
                Verdict::Paused(reason) => stop = Some(reason.clone()),
                Verdict::Interrupted(_) => stop = Some(Stop::Interrupted),
                Verdict::Stuck(_) => stop = Some(Stop::Stuck),
                _ => {}
            }
            if plan.complete(slot, verdict.clone()) {
                continue;
            }
            if matches!(verdict, Verdict::Review(_) | Verdict::Blocked(_)) {
                round.completed();
            }
            if let Err(err) = completed(ctx, file, &pick.slug, &verdict, seconds, &mut stderr) {
                error = Some(err);
            }
        }
        Ok(())
    })?;
    round.finish(&mut stderr)?;
    ctx.spend = spend;
    if lock::is_interrupted() {
        stop = Some(Stop::Interrupted);
        error = None;
    }
    if error.is_none()
        && let Some(reason) = &stop
        && !reason.recoverable(ctx.args.resume || ctx.quota.stopped())
    {
        ctx.journal
            .finish(&stamp(ctx.clock), ctx.env, ctx.cli.wait.as_deref())?;
    }
    let mut report = plan.report;
    let mut rows = Vec::new();
    let (mut reviewed, mut blocked) = (0, 0);
    for (slug, verdict, mode) in plan.rows {
        let Some(verdict) = verdict else {
            return Err(MedhaError::Failure(format!(
                "{slug}: the result is missing"
            )));
        };
        match mode {
            Mode::Fresh => {}
            Mode::Relaunch => report.push_str(&format!("{slug}: relaunched\n")),
            Mode::Verify => report.push_str(&format!("{slug}: continued at verify\n")),
        }
        let summary = match &verdict {
            Verdict::Review(trace) => {
                reviewed += 1;
                format!("review ({trace})")
            }
            Verdict::Blocked(reason) => {
                blocked += 1;
                format!("blocked ({reason})")
            }
            Verdict::Skipped(why) => format!("skipped: {}", why.trim_start_matches("skipped: ")),
            Verdict::Interrupted(state) => format!("interrupted ({state})"),
            Verdict::Stuck(state) => state.clone(),
            Verdict::Paused(_) => "in-progress (quota)".into(),
            Verdict::NoSlot => "review-cap".into(),
        };
        report.push_str(&format!("{slug}: {summary}\n"));
        rows.push((slug, verdict));
    }
    if let Some(err) = error {
        report.push_str("stop: admission-error\n");
        let mut out = VerbOutput::new(report, stderr);
        digest::finish(ctx, file, &ctx.journal.started, &rows, &mut out);
        let _ = write!(std::io::stdout().lock(), "{}", out.stdout);
        let _ = write!(std::io::stderr().lock(), "{}", out.stderr);
        return Err(err);
    }
    let mut out = stop
        .ok_or_else(|| MedhaError::Failure("the stop reason is missing".into()))?
        .finish(report, reviewed, blocked);
    out.stderr = stderr;
    digest::finish(ctx, file, &ctx.journal.started, &rows, &mut out);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completion_reasons_are_single_line_and_bounded() {
        let skip = Verdict::Skipped("worktree: locked\ntry again".into());
        assert_eq!(detail(&skip), ": worktree: locked try again");
        let blocked = Verdict::Blocked("é".repeat(170));
        assert_eq!(detail(&blocked), format!(": {}", "é".repeat(160)));
        assert_eq!(detail(&Verdict::NoSlot), "");
    }
}
