use std::ffi::OsString;
use std::path::Path;

use crate::error::LoopStop;
use crate::verbs::r#loop::BoardRound;

use super::{Cli, Clock, Ctx, MedhaError, Stop, lock, stamp};

pub(super) struct Round<'a> {
    board: Option<BoardRound>,
    open: bool,
    pending: bool,
    cli: &'a Cli,
    clock: &'a dyn Clock,
    env: &'a dyn Fn(&str) -> Option<OsString>,
}

impl<'a> Round<'a> {
    pub(super) fn new(ctx: &Ctx<'a>, dir: &Path) -> Result<Self, MedhaError> {
        Ok(Self {
            board: BoardRound::load(dir)?,
            open: false,
            pending: false,
            cli: ctx.cli,
            clock: ctx.clock,
            env: ctx.env,
        })
    }

    pub(super) fn due(&self) -> bool {
        self.board.is_some() && (!self.open || self.pending)
    }

    pub(super) fn completed(&mut self) {
        self.pending = true;
    }

    pub(super) fn before(&mut self, stderr: &mut String) -> Result<Option<Stop>, MedhaError> {
        let Some(board) = &mut self.board else {
            return Ok(None);
        };
        let now = stamp(self.clock);
        if !self.open {
            board.boundary(self.cli, &now, self.env, stderr, true)?;
            self.open = true;
        } else if std::mem::take(&mut self.pending)
            && let Some((reason, detail)) = board.between(self.cli, &now, self.env, stderr)?
        {
            return Ok(Some(match reason {
                LoopStop::BudgetUsd => Stop::BudgetUsd(detail),
                LoopStop::BudgetTokens => Stop::BudgetTokens,
                _ => Stop::Loop(reason, detail),
            }));
        }
        Ok(None)
    }

    pub(super) fn finish(&mut self, stderr: &mut String) -> Result<(), MedhaError> {
        if self.open
            && let Some(board) = &mut self.board
        {
            self.open = false;
            let now = stamp(self.clock);
            if lock::is_interrupted() {
                return board.abort(self.cli, &now, self.env);
            }
            if let Err(err) = board.boundary(self.cli, &now, self.env, stderr, false) {
                board.abort(self.cli, &now, self.env)?;
                if !lock::is_interrupted() {
                    return Err(err);
                }
            }
        }
        Ok(())
    }
}

impl Drop for Round<'_> {
    fn drop(&mut self) {
        if let Err(err) = self.finish(&mut String::new()) {
            eprintln!("medha: could not finish the run round: {err}");
        }
    }
}
