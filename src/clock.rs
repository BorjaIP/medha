//! Injected time. Every timestamp the ledger writes comes from a [`Clock`].

use chrono::NaiveDateTime;

use crate::error::MedhaError;

/// The ledger's timestamp format, minute resolution: `YYYY-MM-DD HH:MM`.
pub const FORMAT: &str = "%Y-%m-%d %H:%M";

/// Name of the environment override, shared with the shell scripts.
pub const ENV_NOW: &str = "MDN_NOW";

pub trait Clock {
    fn now(&self) -> NaiveDateTime;
}

/// The wall clock in local time, like `date '+%Y-%m-%d %H:%M'` in the scripts.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> NaiveDateTime {
        chrono::Local::now().naive_local()
    }
}

/// A clock frozen at one instant, for tests and for `--now` / `MDN_NOW`.
#[derive(Debug, Clone, Copy)]
pub struct FixedClock(pub NaiveDateTime);

impl Clock for FixedClock {
    fn now(&self) -> NaiveDateTime {
        self.0
    }
}

/// Parse `YYYY-MM-DD HH:MM` strictly: anything that does not round-trip to the
/// same text (`2026-1-9 4:5`, trailing spaces, seconds) is rejected, because
/// the value is written into the ledger verbatim.
///
/// # Errors
/// [`MedhaError::Usage`] (exit 2) when `text` is not in that format.
pub fn parse_stamp(text: &str, source: &str) -> Result<NaiveDateTime, MedhaError> {
    NaiveDateTime::parse_from_str(text, FORMAT)
        .ok()
        .filter(|parsed| parsed.format(FORMAT).to_string() == text)
        .ok_or_else(|| {
            MedhaError::Usage(format!(
                "{source}: cannot parse {text:?}, expected \"YYYY-MM-DD HH:MM\""
            ))
        })
}

/// Pick the clock: the `--now` flag, then `MDN_NOW`, then the system clock.
///
/// An empty `MDN_NOW` counts as unset, matching `${MDN_NOW:-...}` in the
/// scripts. When the flag is present the environment is not consulted, so a
/// bad `MDN_NOW` cannot break an explicit `--now`.
///
/// # Errors
/// [`MedhaError::Usage`] (exit 2) when the chosen override is unparsable.
pub fn resolve(flag: Option<&str>, env: Option<&str>) -> Result<Box<dyn Clock>, MedhaError> {
    if let Some(text) = flag {
        return Ok(Box::new(FixedClock(parse_stamp(text, "--now")?)));
    }
    match env.filter(|text| !text.is_empty()) {
        Some(text) => Ok(Box::new(FixedClock(parse_stamp(text, ENV_NOW)?))),
        None => Ok(Box::new(SystemClock)),
    }
}
