use std::path::Path;

use chrono::{NaiveDateTime, NaiveTime, Timelike};

use crate::cli::RunArgs;
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::night::{self, State};
use crate::verbs::r#loop::declared_night;

fn closing(now: NaiveDateTime, at: NaiveTime) -> Result<NaiveDateTime, MedhaError> {
    let date = if (at.hour(), at.minute()) < (now.hour(), now.minute()) {
        now.date()
            .succ_opt()
            .ok_or_else(|| MedhaError::Usage("Date out of range".into()))?
    } else {
        now.date()
    };
    Ok(date.and_time(at))
}

pub(super) fn apply(
    args: &mut RunArgs,
    dir: &Path,
    clock: &dyn Clock,
) -> Result<Option<NaiveDateTime>, MedhaError> {
    if !args.resume
        && let Some(label) = &args.harness
        && label.contains(',')
    {
        return Err(MedhaError::Usage(format!(
            "config.md: driver not declared: {label}"
        )));
    }
    let night = if args.preset.is_some() {
        let night = declared_night(dir)?;
        if night.auto_merge {
            return Err(MedhaError::Contract(
                "loop.md: night-merge: auto is incompatible with --preset night; the preset supports neither --no-auto nor a merge policy override".into(),
            ));
        }
        args.tasks.get_or_insert(night.tasks.unwrap_or(5) as usize);
        if !args.resume && args.harness.is_none() && args.command.is_empty() {
            if night.harness.is_empty() {
                return Err(MedhaError::Contract(
                    "loop.md: set night-harness or pass --harness with --preset night".into(),
                ));
            }
            args.harness = Some(night.harness.join(","));
        }
        night
    } else {
        night::Night::default()
    };
    if let Some(text) = &args.until {
        let until =
            night::clock(text).ok_or_else(|| MedhaError::Usage("--until needs HH:MM".into()))?;
        return closing(clock.now(), until).map(Some);
    }
    let Some(window) = night.window else {
        return Ok(None);
    };
    let now = clock.now();
    if night.state(now) != State::Inside {
        return Ok(Some(now));
    }
    closing(now, window.end).map(Some)
}
