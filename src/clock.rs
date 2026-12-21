use chrono::NaiveDateTime;

use crate::error::MedhaError;

pub const FORMAT: &str = "%Y-%m-%d %H:%M";

pub const ENV_NOW: &str = "MDN_NOW";

pub trait Clock {
    fn now(&self) -> NaiveDateTime;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> NaiveDateTime {
        chrono::Local::now().naive_local()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FixedClock(pub NaiveDateTime);

impl Clock for FixedClock {
    fn now(&self) -> NaiveDateTime {
        self.0
    }
}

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

pub fn resolve(flag: Option<&str>, env: Option<&str>) -> Result<Box<dyn Clock + Sync>, MedhaError> {
    if let Some(text) = flag {
        return Ok(Box::new(FixedClock(parse_stamp(text, "--now")?)));
    }
    match env.filter(|text| !text.is_empty()) {
        Some(text) => Ok(Box::new(FixedClock(parse_stamp(text, ENV_NOW)?))),
        None => Ok(Box::new(SystemClock)),
    }
}
