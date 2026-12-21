use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};

use crate::harness;

const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const MAX_TASKS: u32 = 999;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub start: NaiveTime,
    pub end: NaiveTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Days(u8);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Night {
    pub window: Option<Window>,
    pub days: Option<Days>,
    pub tasks: Option<u32>,
    pub harness: Vec<String>,
    pub auto_merge: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    NoWindow,
    Outside,
    DayNotAllowed(NaiveDate),
    Inside,
}

impl Days {
    pub const ALL: Days = Days(0x7f);

    #[must_use]
    pub fn allows(self, date: NaiveDate) -> bool {
        (self.0 >> date.weekday().num_days_from_monday()) & 1 == 1
    }

    #[must_use]
    pub fn every_day(self) -> bool {
        self == Days::ALL
    }

    #[must_use]
    pub fn names(self) -> String {
        DAYS.iter()
            .enumerate()
            .filter(|(at, _)| (self.0 >> at) & 1 == 1)
            .map(|(_, name)| *name)
            .collect::<Vec<_>>()
            .join(",")
    }
}

impl Window {
    #[must_use]
    pub fn text(self) -> String {
        format!(
            "{}-{}",
            self.start.format("%H:%M"),
            self.end.format("%H:%M")
        )
    }

    #[must_use]
    pub fn minutes(self) -> i64 {
        let span = (self.end - self.start).num_minutes();
        if span > 0 { span } else { span + 24 * 60 }
    }

    fn opened(self, now: NaiveDateTime) -> Option<NaiveDate> {
        let at = now.time();
        if self.start < self.end {
            (self.start <= at && at < self.end).then(|| now.date())
        } else if at >= self.start {
            Some(now.date())
        } else if at < self.end {
            now.date().pred_opt()
        } else {
            None
        }
    }
}

impl Night {
    #[must_use]
    pub fn state(&self, now: NaiveDateTime) -> State {
        let Some(window) = self.window else {
            return State::NoWindow;
        };
        match window.opened(now) {
            None => State::Outside,
            Some(date) if self.days.unwrap_or(Days::ALL).allows(date) => State::Inside,
            Some(date) => State::DayNotAllowed(date),
        }
    }

    #[must_use]
    pub fn next(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        let window = self.window?;
        let days = self.days.unwrap_or(Days::ALL);
        (0..=7)
            .map(|ahead| (now.date() + Duration::days(ahead)).and_time(window.start))
            .find(|at| *at > now && days.allows(at.date()))
    }

    #[must_use]
    pub fn declared(&self) -> String {
        let mut out = String::new();
        if let Some(window) = self.window {
            out.push_str(&format!("night: {}\n", window.text()));
        }
        if let Some(days) = self.days {
            out.push_str(&format!("night-days: {}\n", days.names()));
        }
        if let Some(tasks) = self.tasks {
            out.push_str(&format!("night-tasks: {tasks}\n"));
        }
        if !self.harness.is_empty() {
            out.push_str(&format!("night-harness: {}\n", self.harness.join(",")));
        }
        out
    }
}

pub(crate) fn clock(text: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(text, "%H:%M")
        .ok()
        .filter(|at| at.format("%H:%M").to_string() == text)
}

pub fn parse_window(value: &str) -> Result<Window, String> {
    let bad = || format!("night: expected HH:MM-HH:MM, got \"{value}\"");
    let (from, to) = value.split_once('-').ok_or_else(bad)?;
    let start = clock(from).ok_or_else(bad)?;
    let end = clock(to).ok_or_else(bad)?;
    if start == end {
        return Err(format!(
            "night: \"{value}\" opens and closes at the same minute"
        ));
    }
    Ok(Window { start, end })
}

pub fn parse_days(value: &str) -> Result<Days, String> {
    let bad =
        || format!("night-days: expected a comma list or a range of mon..sun, got \"{value}\"");
    let day = |text: &str| DAYS.iter().position(|name| *name == text.trim());
    let mut bits = 0u8;
    for item in value.split(',') {
        let (from, to) = match item.split_once('-') {
            Some((from, to)) => (day(from).ok_or_else(bad)?, day(to).ok_or_else(bad)?),
            None => {
                let only = day(item).ok_or_else(bad)?;
                (only, only)
            }
        };
        let mut at = from;
        loop {
            bits |= 1 << at;
            if at == to {
                break;
            }
            at = (at + 1) % 7;
        }
    }
    Ok(Days(bits))
}

pub fn parse_tasks(value: &str) -> Result<u32, String> {
    value
        .parse::<u32>()
        .ok()
        .filter(|_| value.bytes().all(|byte| byte.is_ascii_digit()))
        .filter(|tasks| (1..=MAX_TASKS).contains(tasks))
        .ok_or_else(|| format!("night-tasks: expected 1 to {MAX_TASKS}, got \"{value}\""))
}

pub fn parse_harness(value: &str) -> Result<Vec<String>, String> {
    let names: Vec<String> = value
        .split(',')
        .map(|name| name.trim().to_owned())
        .collect();
    match names.iter().find(|name| !harness::known(name)) {
        Some(name) => Err(format!("night-harness: unknown harness \"{name}\"")),
        None => Ok(names),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap_or_default()
    }

    fn night(window: &str, days: &str) -> Night {
        Night {
            window: parse_window(window).ok(),
            days: parse_days(days).ok(),
            ..Night::default()
        }
    }

    #[test]
    fn a_window_inside_one_day_opens_and_closes_on_it() {
        let night = night("01:00-05:00", "mon-sun");
        assert_eq!(night.state(at("2026-12-14 03:00")), State::Inside);
        assert_eq!(night.state(at("2026-12-14 05:00")), State::Outside);
        assert_eq!(night.state(at("2026-12-14 00:59")), State::Outside);
    }

    #[test]
    fn a_window_crossing_midnight_counts_from_the_day_it_opens() {
        let night = night("22:00-06:00", "mon-fri");
        assert_eq!(night.state(at("2026-12-14 23:00")), State::Inside);
        assert_eq!(night.state(at("2026-12-15 03:00")), State::Inside);
        assert_eq!(night.state(at("2026-12-15 06:00")), State::Outside);
        let friday_to_saturday = at("2026-12-19 03:00");
        assert_eq!(night.state(friday_to_saturday), State::Inside);
        let saturday_to_sunday = at("2026-12-20 03:00");
        assert_eq!(
            night.state(saturday_to_sunday),
            State::DayNotAllowed(at("2026-12-19 00:00").date())
        );
    }

    #[test]
    fn the_next_opening_skips_a_day_that_is_not_allowed() {
        let night = night("22:00-06:00", "mon-fri");
        assert_eq!(
            night.next(at("2026-12-18 23:00")),
            Some(at("2026-12-21 22:00"))
        );
        assert_eq!(
            night.next(at("2026-12-14 21:59")),
            Some(at("2026-12-14 22:00"))
        );
        assert_eq!(
            night.next(at("2026-12-14 22:00")),
            Some(at("2026-12-15 22:00"))
        );
    }

    #[test]
    fn days_read_as_a_list_a_range_or_a_wrapping_range() {
        assert_eq!(
            parse_days("mon-fri").map(Days::names).as_deref(),
            Ok("mon,tue,wed,thu,fri")
        );
        assert_eq!(
            parse_days("sat, mon").map(Days::names).as_deref(),
            Ok("mon,sat")
        );
        assert_eq!(
            parse_days("sat-mon").map(Days::names).as_deref(),
            Ok("mon,sat,sun")
        );
        assert!(parse_days("mon-sun").is_ok_and(Days::every_day));
        assert!(parse_days("monday").is_err());
        assert!(parse_days("mon,").is_err());
    }

    #[test]
    fn an_unreadable_value_is_refused() {
        for bad in [
            "22:00",
            "22:00-22:00",
            "6:00-07:00",
            "25:00-01:00",
            "22:00-06:00 ",
        ] {
            assert!(parse_window(bad).is_err(), "{bad}");
        }
        for bad in ["0", "1000", "+3", "x", ""] {
            assert!(parse_tasks(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_tasks("3"), Ok(3));
        assert!(parse_harness("claude-code,nope").is_err());
        assert_eq!(
            parse_harness("claude-code, codex"),
            Ok(vec!["claude-code".to_owned(), "codex".to_owned()])
        );
    }

    #[test]
    fn a_window_knows_its_length() {
        assert_eq!(parse_window("22:00-06:00").map(Window::minutes), Ok(480));
        assert_eq!(parse_window("01:00-05:30").map(Window::minutes), Ok(270));
    }
}
