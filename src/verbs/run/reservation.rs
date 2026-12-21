use std::path::Path;

use crate::verbs::r#loop::usd::{self, Admission};

use super::select::Pick;
use super::{Ctx, LockOptions, MedhaError, Stop, lock};

#[derive(Default)]
pub(super) struct Reservation {
    remaining: Option<u64>,
}

impl Reservation {
    pub(super) fn reserve(&mut self, budget: Admission, tokens: Option<u64>) -> Option<Stop> {
        let available = match budget {
            Admission::Uncapped => return None,
            Admission::Stop(detail) => return Some(Stop::BudgetUsd(detail)),
            Admission::Open { tokens_left } => tokens_left,
        };
        let requested = tokens?;
        let remaining = self.remaining.get_or_insert(available);
        let Some(left) = (*remaining).min(available).checked_sub(requested) else {
            return Some(Stop::BudgetTokens);
        };
        *remaining = left;
        None
    }
}

pub(super) fn single(ctx: &Ctx, dir: &Path, pick: &Pick) -> Result<Option<Stop>, MedhaError> {
    let tokens = pick.tokens(&ctx.fallback);
    let options = LockOptions::from_env(ctx.env, ctx.cli.wait.as_deref())?;
    let _guard = lock::acquire_with(dir, &options, ctx.env)?;
    let budget = usd::admission(dir, tokens.is_some())?;
    Ok(Reservation::default().reserve(budget, tokens))
}
