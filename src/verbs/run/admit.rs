use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use crate::verbs::r#loop::usd;

use super::reservation::Reservation;
use super::select::Pick;
use super::touch::Touch;
use super::{
    Ctx, Document, LockOptions, MedhaError, Mode, Stop, Verdict, caps_a_run, dir_of, lock, ordered,
    recovery, review_state, skip_reason, state_file,
};

pub(super) enum Admission {
    Launch(Box<Pick>, Mode, usize),
    Wait,
    Round,
    Stop(Stop),
}

#[derive(Default)]
pub(super) struct Plan {
    deferred: VecDeque<usize>,
    attempted: usize,
    seen: HashSet<String>,
    prior: usize,
    reserved: usize,
    draining: bool,
    reservation: Reservation,
    running: HashMap<String, Touch>,
    pub rows: Vec<(String, Option<Verdict>, Mode)>,
    pub report: String,
}

impl Plan {
    pub fn new(ctx: &Ctx) -> Self {
        Self {
            attempted: ctx.journal.workers.len(),
            seen: ctx.journal.workers.iter().map(|w| w.0.clone()).collect(),
            report: ctx.journal.report.clone(),
            ..Self::default()
        }
    }

    pub fn idle(&self) -> bool {
        self.running.is_empty()
    }

    pub fn complete(&mut self, slot: usize, verdict: Verdict) -> bool {
        let (slug, result, mode) = &mut self.rows[slot];
        self.running.remove(slug);
        self.draining = !self.running.is_empty();
        if !self.draining {
            self.reservation = Reservation::default();
        }
        let transient = slot >= self.reserved
            && *mode == Mode::Fresh
            && matches!(&verdict, Verdict::Skipped(why) if super::retry::transient(why));
        if transient || matches!(&verdict, Verdict::Skipped(why) if why == "bad-base") {
            self.attempted -= 1;
        }
        let defer = transient && result.is_none();
        if defer {
            self.deferred.push_back(slot);
        }
        *result = Some(verdict);
        defer
    }

    fn retry_pick(
        &mut self,
        slot: usize,
        ctx: &Ctx,
        doc: &Document,
    ) -> Result<Option<(Pick, Mode)>, MedhaError> {
        let (slug, _, mode) = &self.rows[slot];
        if *mode == Mode::Fresh {
            return Ok(ordered(doc)
                .into_iter()
                .find(|job| job.slug == *slug)
                .map(|job| (job, *mode)));
        }
        let worker = ctx
            .journal
            .workers
            .iter()
            .find(|w| w.0 == *slug)
            .ok_or_else(|| MedhaError::Failure(format!("{slug}: the journal entry is missing")))?;
        recovery::resume(doc, ctx.repo, worker, &mut self.report)
    }

    fn exhausted(&self, stop: Stop) -> Admission {
        if self.idle() {
            Admission::Stop(stop)
        } else {
            Admission::Wait
        }
    }

    pub fn next(
        &mut self,
        ctx: &Ctx,
        file: &Path,
        failure_stop: Option<Stop>,
        round_due: bool,
    ) -> Result<Admission, MedhaError> {
        if self.prior == ctx.journal.workers.len()
            && let Some(stop) = failure_stop
        {
            return Ok(Admission::Stop(stop));
        }
        if let Err(stop) = ctx.quota.wait(ctx) {
            return Ok(Admission::Stop(stop));
        }
        let dir = dir_of(file);
        if lock::is_interrupted() {
            return Ok(Admission::Stop(Stop::Interrupted));
        }
        if state_file(&dir, "stop").exists() {
            return Ok(Admission::Stop(Stop::Halted));
        }
        if self.running.len() >= usize::from(ctx.args.parallel.unwrap_or(1)) {
            return Ok(Admission::Wait);
        }
        let options = LockOptions::from_env(ctx.env, ctx.cli.wait.as_deref())?;
        let _guard = lock::acquire_with(&dir, &options, ctx.env)?;
        if ctx.deadline.is_some_and(|end| ctx.clock.now() >= end) {
            return Ok(Admission::Stop(Stop::Window));
        }
        let doc = Document::read_file(file)?;
        let (in_review, cap) = review_state(&doc);
        if in_review >= cap
            && self
                .rows
                .iter()
                .any(|(_, verdict, _)| matches!(verdict, Some(Verdict::NoSlot)))
        {
            return Ok(self.exhausted(Stop::ReviewCap { in_review, cap }));
        }
        let mut in_flight = 0;
        for slug in self.running.keys() {
            if !matches!(
                doc.find_task(slug)?.and_then(|task| task.status()),
                Some("review" | "blocked")
            ) {
                in_flight += 1;
            }
        }
        let mut picks = ordered(&doc).into_iter();
        loop {
            let retry = self.deferred.front().copied();
            let prior = ctx.journal.workers.get(self.prior);
            let (pick, mode) = if let Some(slot) = retry {
                let Some(job) = self.retry_pick(slot, ctx, &doc)? else {
                    self.deferred.pop_front();
                    continue;
                };
                job
            } else if let Some(worker) = prior {
                let Some(job) = recovery::resume(&doc, ctx.repo, worker, &mut self.report)? else {
                    self.prior += 1;
                    continue;
                };
                job
            } else {
                if let Some(stop) = failure_stop {
                    return Ok(Admission::Stop(stop));
                }
                if self.attempted >= ctx.journal.tasks {
                    return Ok(self.exhausted(Stop::Tasks(self.attempted)));
                }
                let Some(pick) = picks.find(|pick| !self.seen.contains(&pick.slug)) else {
                    return Ok(self.exhausted(Stop::Drained));
                };
                (pick, Mode::Fresh)
            };
            let touch = Touch::read(&doc, &pick.slug);
            let skip = if mode != Mode::Fresh {
                None
            } else if matches!(touch, Touch::Unknown) {
                Some("skipped: touch:: missing or invalid".to_owned())
            } else {
                skip_reason(&pick, caps_a_run(&ctx.fallback))
            };
            if let Some(reason) = skip {
                if let Some(slot) = retry {
                    self.deferred.pop_front();
                    self.rows[slot].1 = Some(Verdict::Skipped(reason));
                    continue;
                }
                self.seen.insert(pick.slug.clone());
                self.prior += usize::from(prior.is_some());
                self.rows
                    .push((pick.slug, Some(Verdict::Skipped(reason)), mode));
                continue;
            }
            if in_flight >= cap.saturating_sub(in_review) {
                return Ok(self.exhausted(Stop::ReviewCap { in_review, cap }));
            }
            if self.running.values().any(|other| touch.conflicts(other)) {
                if prior.is_some() || retry.is_some() {
                    return Ok(Admission::Wait);
                }
                continue;
            }
            if round_due {
                return Ok(Admission::Round);
            }
            if mode != Mode::Verify {
                let tokens = pick.tokens(&ctx.fallback);
                let budget = usd::admission(&dir, tokens.is_some())?;
                if self.draining && matches!(budget, usd::Admission::Open { .. }) {
                    return Ok(Admission::Wait);
                }
                if let Some(stop) = self.reservation.reserve(budget, tokens) {
                    return Ok(Admission::Stop(stop));
                }
            }
            if mode != Mode::Verify && ctx.command.is_empty() {
                return Err(MedhaError::Refusal(format!(
                    "{}{}: supply the driver after -- to resume",
                    self.report, pick.slug
                )));
            }
            if lock::is_interrupted() {
                return Ok(Admission::Stop(Stop::Interrupted));
            }
            let slot = if let Some(slot) = self.deferred.pop_front() {
                self.attempted += 1;
                self.rows[slot].2 = mode;
                slot
            } else {
                if prior.is_some() {
                    self.prior += 1;
                    self.reserved = self.rows.len() + 1;
                } else {
                    self.attempted += 1;
                    self.seen.insert(pick.slug.clone());
                }
                self.rows.push((pick.slug.clone(), None, mode));
                self.rows.len() - 1
            };
            self.running.insert(pick.slug.clone(), touch);
            return Ok(Admission::Launch(Box::new(pick), mode, slot));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resumed_transient_skip_keeps_the_original_slot() {
        let mut plan = Plan {
            attempted: 1,
            rows: vec![("one".into(), None, Mode::Relaunch)],
            ..Plan::default()
        };
        plan.complete(
            0,
            Verdict::Skipped("start: lock timed out after 0s: vault".into()),
        );
        assert_eq!(plan.attempted, 1);
    }

    #[test]
    fn transient_skips_free_budget_and_requeue_only_once() {
        let mut plan = Plan {
            attempted: 1,
            rows: vec![("one".into(), None, Mode::Fresh)],
            running: HashMap::from([("one".into(), Touch::Absent)]),
            ..Plan::default()
        };
        let skipped = Verdict::Skipped("start: lock timed out after 0s: vault".into());
        plan.complete(0, skipped.clone());
        assert_eq!(plan.attempted, 0);
        assert!(plan.idle());
        assert_eq!(plan.deferred.pop_front(), Some(0));
        plan.attempted += 1;
        plan.complete(0, skipped);
        assert_eq!(plan.attempted, 0);
        assert!(plan.deferred.is_empty());
    }
}
