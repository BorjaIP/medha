use std::ffi::OsString;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::cli::ExecArgs;
use crate::verbs::POLL;
use crate::verbs::exec::{Launch, Spend};
use crate::verbs::r#loop::usd;

use super::fault::Fail;
use super::select::Pick;
use super::{Ctx, RunArgs, Stop, VerbOutput, lock, retry, state_file};

#[path = "drivers.rs"]
pub(super) mod drivers;

pub(super) struct Gate<'a> {
    alternatives: Vec<crate::config::Driver>,
    dir: &'a Path,
    maximum: Duration,
    total: Duration,
    state: Mutex<State>,
}

struct State {
    labels: std::collections::BTreeMap<String, String>,
    hits: u64,
    next: Duration,
    paused: Duration,
    active: Option<(Instant, Duration)>,
    stop: Option<Stop>,
}

impl State {
    fn close_interval(&mut self, now: Instant) {
        if let Some((start, delay)) = self.active.take() {
            self.paused += now.duration_since(start).min(delay);
        }
    }

    fn hit(&mut self, now: Instant, maximum: Duration, total: Duration) -> Duration {
        self.close_interval(now);
        self.hits += 1;
        let delay = self.next.min(maximum);
        self.next = delay.saturating_mul(2);
        if delay > total.saturating_sub(self.paused) {
            self.stop.get_or_insert(Stop::Quota);
        } else if self.stop.is_none() {
            self.active = Some((now, delay));
        }
        delay
    }
}

impl<'a> Gate<'a> {
    pub(super) fn new(
        args: &RunArgs,
        dir: &'a Path,
        env: &dyn Fn(&str) -> Option<OsString>,
        alternatives: Vec<crate::config::Driver>,
    ) -> Self {
        let factor = env("MEDHA_QUOTA_SCALE")
            .and_then(|s| s.to_str()?.parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n > 0.0)
            .unwrap_or(1.0);
        let scaled = |value: Duration| {
            Duration::try_from_secs_f64(value.as_secs_f64() * factor)
                .unwrap_or(Duration::MAX)
                .max(Duration::from_millis(1))
        };
        Self {
            dir,
            alternatives,
            maximum: scaled(args.quota_max_wait),
            total: scaled(args.quota_total),
            state: Mutex::new(State {
                labels: Default::default(),
                hits: 0,
                next: scaled(args.quota_wait),
                paused: Duration::ZERO,
                active: None,
                stop: None,
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn stopped(&self) -> bool {
        self.state().stop.is_some()
    }

    pub(super) fn digest(&self, stop: &str) -> String {
        let state = self.state();
        let hits = state.hits;
        let seconds = state.paused.as_secs_f64();
        let ended = if stop == "stop: quota" { "yes" } else { "no" };
        format!("\n## Quota\n\nhits: {hits} · paused: {seconds:.3}s · ended on quota: {ended}\n")
    }

    pub(super) fn wait(&self, ctx: &Ctx) -> Result<(), Stop> {
        loop {
            let mut state = self.state();
            if let Some(reason) = &state.stop {
                return Err(reason.clone());
            }
            let Some((start, delay)) = state.active else {
                return Ok(());
            };
            let now = Instant::now();
            let remaining = delay.saturating_sub(now.duration_since(start));
            if lock::is_interrupted() {
                state.stop = Some(Stop::Interrupted);
            } else if state_file(self.dir, "stop").exists()
                || ctx.deadline.is_some_and(|end| ctx.clock.now() >= end)
            {
                state.stop = Some(Stop::Quota);
            } else if !remaining.is_zero() {
                drop(state);
                std::thread::sleep(remaining.min(POLL));
                continue;
            }
            state.close_interval(now);
            return state.stop.clone().map_or(Ok(()), Err);
        }
    }

    fn pause(&self, ctx: &Ctx, pick: &Pick) -> Result<(), Fail> {
        let delay = self.state().hit(Instant::now(), self.maximum, self.total);
        let wake = chrono::TimeDelta::from_std(delay)
            .ok()
            .and_then(|duration| ctx.clock.now().checked_add_signed(duration))
            .map_or_else(|| format!("+{}s", delay.as_secs()), |at| at.to_string());
        retry::step(ctx.args.parallel.unwrap_or(1) > 1, || {
            ctx.phase(pick, "paused", 0, &wake)
        })
        .map_err(|err| {
            eprintln!("medha: could not record the pause: {err}");
            Fail::Paused(Stop::Stuck)
        })
    }

    pub(super) fn launch(
        &self,
        ctx: &Ctx,
        pick: &Pick,
        args: &ExecArgs,
        launch: &Launch,
        brief: &Path,
        usage: &mut Vec<Spend>,
    ) -> Result<(VerbOutput, i32), Fail> {
        loop {
            self.wait(ctx).map_err(Fail::Paused)?;
            if self.state().hits > 0 {
                match usd::stop(self.dir) {
                    Ok(Some(detail)) => {
                        let stop = Stop::BudgetUsd(detail);
                        self.state().stop = Some(stop.clone());
                        return Err(Fail::Paused(stop));
                    }
                    Ok(None) => {}
                    Err(err) => {
                        eprintln!("medha: could not read the budget: {err}");
                        return Err(Fail::Paused(Stop::Stuck));
                    }
                }
            }
            let (out, code, spend) = self.try_drivers(ctx, pick, args, launch, brief)?;
            let hit = spend.as_ref().is_some_and(|s| s.quota);
            if !hit {
                if let Some(entry) = &spend
                    && let Err(err) = ctx.journal.usage(&pick.slug, entry, ctx.env)
                {
                    eprintln!("medha: warning: could not record the usage: {err}");
                }
                let deadline = spend.as_ref().and_then(|s| s.reason.as_deref()) == Some("deadline");
                usage.extend(spend);
                if deadline {
                    return Err(Fail::Task("deadline".into()));
                }
                return Ok((out, code));
            }
            self.pause(ctx, pick)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_hits_count_once_toward_the_pause_cap() {
        let seconds = Duration::from_secs;
        let mut state = State {
            labels: Default::default(),
            hits: 0,
            next: seconds(10),
            paused: Duration::ZERO,
            active: None,
            stop: None,
        };
        let start = Instant::now();
        let hit = |state: &mut State, at| state.hit(start + seconds(at), seconds(30), seconds(55));
        assert_eq!(hit(&mut state, 0), seconds(10));
        assert_eq!(hit(&mut state, 5), seconds(20));
        assert_eq!(hit(&mut state, 27), seconds(30));
        assert_eq!(state.paused, seconds(25));
        assert!(state.stop.is_none());
        hit(&mut state, 60);
        assert!(matches!(state.stop, Some(Stop::Quota)));
        assert_eq!(state.paused, seconds(55));
        assert_eq!(state.hits, 4);
    }
}
