use std::ffi::OsString;
use std::path::Path;

use crate::budget::usd;
use crate::cli::{Cli, LoopArgs};
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::verbs::io_failure;

use super::contract::contract;
use super::dispatch;
use super::iter;
use super::log::{current_round, round_wall};
use super::world::World;

pub(crate) struct GoalRound {
    world: World,
    pub(crate) stop: String,
}

impl GoalRound {
    pub(crate) fn load(dir: &Path, tree: &Path) -> Result<Self, MedhaError> {
        let loop_md = dir.join("loop.md");
        let text = std::fs::read_to_string(&loop_md).map_err(|err| io_failure(&loop_md, &err))?;
        let contract = contract(&loop_md, &text)?;
        let stop = contract.stop.clone().ok_or_else(|| {
            MedhaError::Contract(format!("{}: --goal needs stop:", loop_md.display()))
        })?;
        let note = dir.join("project.md");
        let world = World {
            tree: Some(tree.to_owned()),
            dir: dir.to_owned(),
            doc: Document::read_file(&note)?,
            note,
            loop_md,
            log: crate::paths::state_file(dir, "loop-log.md"),
            contract,
        };
        Ok(Self { world, stop })
    }

    pub(crate) fn open(
        &mut self,
        cli: &Cli,
        now: &str,
        env: &dyn Fn(&str) -> Option<OsString>,
        stderr: &mut String,
    ) -> Result<(), MedhaError> {
        if self.world.contract.round > 0 && current_round(&self.world)?.end.is_empty() {
            return Ok(());
        }
        let args = LoopArgs {
            command: Some("round-start".to_owned()),
            operand: None,
            project: None,
            kpi: None,
            failing: None,
        };
        let out = dispatch::dispatch(&self.world, "round-start", None, &args, cli, now, env)?;
        stderr.push_str(&out.stderr);
        *self = Self::load(&self.world.dir, &self.world.run_dir())?;
        Ok(())
    }

    pub(crate) fn check(
        &self,
        now: &str,
        stderr: &mut String,
        env: &dyn Fn(&str) -> Option<OsString>,
    ) -> Result<Option<(String, i32)>, MedhaError> {
        Ok(dispatch::check(&self.world, now, env, stderr)?
            .map(|(reason, _)| (reason.as_str().to_owned(), reason.code())))
    }

    pub(crate) fn position(&self) -> Result<(u64, usize), MedhaError> {
        Ok((
            self.world.contract.round,
            current_round(&self.world)?.iters.len(),
        ))
    }

    pub(crate) fn recover(&self, (round, index): (u64, usize)) -> Result<String, MedhaError> {
        let logged = current_round(&self.world)?;
        if round != self.world.contract.round
            || !(index..=index.saturating_add(1)).contains(&logged.iters.len())
        {
            return Err(MedhaError::Contract(
                "The round does not match the journal".into(),
            ));
        }
        Ok(logged.iters.get(index).cloned().unwrap_or_default())
    }

    pub(crate) fn record(
        &self,
        cli: &Cli,
        now: &str,
        env: &dyn Fn(&str) -> Option<OsString>,
        stderr: &mut String,
    ) -> Result<String, MedhaError> {
        let (_, reading, _) = iter::iter_end(&self.world, cli, now, env, stderr)?;
        Ok(reading)
    }

    pub(crate) fn remaining(&self, now: &str) -> Result<String, MedhaError> {
        let used = current_round(&self.world)?;
        let caps = &self.world.contract;
        let elapsed = u64::try_from(round_wall(&used, now)?).unwrap_or_default();
        let attempts = u64::try_from(used.attempts).unwrap_or_default();
        let left = |cap: u64, spent: Option<f64>| {
            spent.map_or_else(
                || "unknown".to_owned(),
                |n| cap.saturating_sub(n as u64).to_string(),
            )
        };
        let mut summary = format!(
            "{} tokens, {} calls, {}s, {} attempts",
            left(caps.tokens, used.tokens),
            left(caps.calls, used.calls),
            caps.wall.saturating_sub(elapsed),
            caps.attempts.saturating_sub(attempts)
        );
        if let Some(cap) = caps.cents {
            let cost = used.cents.map_or_else(
                || "unknown usd".to_owned(),
                |n| format!("${}", usd::amount(cap.saturating_sub(n))),
            );
            summary.push_str(&format!(", {cost}"));
        }
        Ok(summary)
    }
}
