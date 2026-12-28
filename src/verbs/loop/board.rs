use std::ffi::OsString;

use crate::cli::{Cli, LoopArgs};
use crate::error::{LoopStop, MedhaError};
use crate::ledger::Document;

use super::{World, contract, dispatch, iter, log, measure, stop_line};

pub(crate) struct BoardRound(World);

impl BoardRound {
    pub(crate) fn load(dir: &std::path::Path) -> Result<Option<Self>, MedhaError> {
        let loop_md = dir.join("loop.md");
        if !loop_md.is_file() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&loop_md)
            .map_err(|err| crate::verbs::io_failure(&loop_md, &err))?;
        let Ok(contract) = contract::contract(&loop_md, &text) else {
            return Ok(None);
        };
        let log = crate::paths::state_file(dir, "loop-log.md");
        if log::read_log(&log, contract.round).is_some_and(|last| last.end.is_empty()) {
            return Ok(None);
        }
        let note = dir.join("project.md");
        Ok(Some(Self(World {
            tree: None,
            dir: dir.to_owned(),
            doc: Document::read_file(&note)?,
            note,
            loop_md,
            log,
            contract,
        })))
    }

    pub(crate) fn boundary(
        &mut self,
        cli: &Cli,
        now: &str,
        env: &dyn Fn(&str) -> Option<OsString>,
        stderr: &mut String,
        start: bool,
    ) -> Result<(), MedhaError> {
        let (command, kpi) = if start {
            ("board-start", None)
        } else {
            let value = measure::run_kpi(&self.0, stop_line::stop_timeout(env), stderr)?;
            ("round-end", Some(value))
        };
        let args = LoopArgs {
            command: Some(command.into()),
            operand: None,
            project: None,
            kpi,
            failing: None,
        };
        let out = dispatch::dispatch(&self.0, command, None, &args, cli, now, env)?;
        stderr.push_str(&out.stderr);
        if start {
            self.0.contract.round += 1;
        }
        Ok(())
    }

    pub(crate) fn between(
        &self,
        cli: &Cli,
        now: &str,
        env: &dyn Fn(&str) -> Option<OsString>,
        stderr: &mut String,
    ) -> Result<Option<(LoopStop, String)>, MedhaError> {
        if self.0.contract.plateau.is_some() {
            iter::iter_end(&self.0, cli, now, env, stderr)?;
        }
        dispatch::check(&self.0, now, env, stderr)
    }

    pub(crate) fn abort(
        &self,
        cli: &Cli,
        now: &str,
        env: &dyn Fn(&str) -> Option<OsString>,
    ) -> Result<(), MedhaError> {
        let options = self.0.options(cli, env)?.for_run_finish();
        let _guard = crate::lock::acquire(&self.0.dir, &options, env, true)?;
        if log::current_round(&self.0)?.end.is_empty() {
            let round = self.0.contract.round;
            measure::append_log(
                &self.0.log,
                &format!("**Round-end:** {round} · ended {now} · kpi unreadable · delta unknown\n"),
            )?;
        }
        Ok(())
    }
}
