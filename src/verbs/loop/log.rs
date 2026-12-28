use std::collections::HashMap;
use std::path::Path;

use chrono::NaiveDateTime;

use crate::clock;
use crate::error::MedhaError;

use super::format::digits;
use super::world::World;

#[derive(Default)]
pub(super) struct Logged {
    pub(super) start: String,
    pub(super) start_kpi: String,
    pub(super) baseline: String,
    pub(super) gates: i64,
    pub(super) cents: Option<u64>,
    pub(super) tokens: Option<f64>,
    pub(super) calls: Option<f64>,
    pub(super) attempts: i64,
    pub(super) end: String,
    pub(super) end_kpi: String,
    pub(super) previous: String,
    pub(super) counts: Vec<String>,
    pub(super) iters: Vec<String>,
}

fn after(text: &str, word: &str) -> String {
    text.strip_prefix(word)
        .and_then(|rest| rest.strip_prefix(' '))
        .unwrap_or("")
        .to_owned()
}

fn amount(text: &str) -> Option<f64> {
    text.parse::<f64>().ok()
}

fn calls_in(first: &str) -> Option<f64> {
    first.split(", ").skip(1).find_map(|part| {
        let digits = part.strip_suffix(" calls")?;
        digits
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then_some(digits)
            .and_then(|digits| digits.parse::<f64>().ok())
    })
}

#[allow(clippy::too_many_lines)]
pub(super) fn read_log(path: &Path, want: u64) -> Option<Logged> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut started: HashMap<u64, String> = HashMap::new();
    let mut values: HashMap<u64, String> = HashMap::new();
    let mut baseline: HashMap<u64, String> = HashMap::new();
    let mut gates: HashMap<u64, i64> = HashMap::new();
    let mut ended: HashMap<u64, String> = HashMap::new();
    let mut closing: HashMap<u64, String> = HashMap::new();
    let mut cents = Some(0u64);
    let mut spent: HashMap<u64, Option<f64>> = HashMap::new();
    let mut calls: HashMap<u64, Option<f64>> = HashMap::new();
    let mut attempts: HashMap<u64, i64> = HashMap::new();
    let mut failing: HashMap<u64, String> = HashMap::new();
    let mut iters: HashMap<u64, Vec<String>> = HashMap::new();
    let mut current = 0u64;

    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let mut fields = line.split(" · ");
        let Some(first) = fields.next() else {
            continue;
        };
        let rest: Vec<&str> = fields.collect();
        let head: Vec<&str> = first.split_whitespace().collect();
        let Some(marker) = head.first() else {
            continue;
        };
        let round_of = head
            .get(1)
            .and_then(|text| text.parse::<u64>().ok())
            .filter(|_| digits(head.get(1).copied().unwrap_or("")));
        match *marker {
            "**Round:**" => {
                let second = rest.first().copied().unwrap_or("");
                if second.starts_with("failing ") {
                    if let Some(round) = round_of {
                        failing.insert(round, after(second, "failing"));
                    }
                    continue;
                }
                let Some(round) = round_of else {
                    continue;
                };
                current = round;
                if current == want {
                    cents = Some(0);
                }
                failing.remove(&round);
                started.insert(round, after(second, "started"));
                values.insert(round, after(rest.get(1).copied().unwrap_or(""), "kpi"));
                baseline.remove(&round);
                gates.remove(&round);
                ended.remove(&round);
                closing.remove(&round);
                spent.remove(&round);
                calls.remove(&round);
                attempts.remove(&round);
                iters.remove(&round);
            }
            "**Iter:**" => {
                let reading = after(rest.get(1).copied().unwrap_or(""), "kpi");
                iters.entry(current).or_default().push(reading);
            }
            "**Round-baseline:**" => {
                if let Some(round) = round_of {
                    baseline.insert(round, after(rest.first().copied().unwrap_or(""), "exit"));
                }
            }
            "**Gate:**" => {
                *gates.entry(current).or_insert(0) += 1;
            }
            "**Attempt:**" => {
                if ended.get(&current).is_none_or(String::is_empty) {
                    *attempts.entry(current).or_insert(0) += 1;
                }
            }
            "**Budget:**" => {
                let open = ended.get(&current).is_none_or(String::is_empty);
                if head.get(1).copied() == Some("spent") && open {
                    if current == want {
                        let cost = first
                            .split(", ")
                            .find_map(|part| part.strip_prefix('$'))
                            .and_then(crate::budget::usd::parse);
                        cents = cents.zip(cost).map(|(sum, cost)| sum.saturating_add(cost));
                    }
                    let token_value = head.get(2).and_then(|text| amount(text));
                    let call_value = calls_in(first);
                    let token_sum = spent.entry(current).or_insert(Some(0.0));
                    *token_sum = token_sum.and_then(|sum| token_value.map(|value| sum + value));
                    let call_sum = calls.entry(current).or_insert(Some(0.0));
                    *call_sum = call_sum.and_then(|sum| call_value.map(|value| sum + value));
                }
            }
            "**Round-end:**" => {
                if let Some(round) = round_of {
                    ended.insert(round, after(rest.first().copied().unwrap_or(""), "ended"));
                    closing.insert(round, after(rest.get(1).copied().unwrap_or(""), "kpi"));
                }
            }
            _ => {}
        }
    }

    let start = started.get(&want)?.clone();
    let mut previous = String::new();
    if let Some(before) = want.checked_sub(1)
        && started.contains_key(&before)
    {
        let closing_before = closing.get(&before).cloned().unwrap_or_default();
        previous = if closing_before.is_empty() {
            values.get(&before).cloned().unwrap_or_default()
        } else {
            closing_before
        };
    }
    let mut counts: Vec<String> = Vec::new();
    let mut round = want;
    while round >= 1 && counts.len() < 3 {
        if let Some(count) = failing.get(&round) {
            counts.insert(0, count.clone());
        }
        round -= 1;
    }
    Some(Logged {
        start,
        start_kpi: values.get(&want).cloned().unwrap_or_default(),
        baseline: baseline.get(&want).cloned().unwrap_or_default(),
        gates: gates.get(&want).copied().unwrap_or(0),
        cents,
        tokens: spent.get(&want).copied().unwrap_or(Some(0.0)),
        calls: calls.get(&want).copied().unwrap_or(Some(0.0)),
        attempts: attempts.get(&want).copied().unwrap_or(0),
        end: ended.get(&want).cloned().unwrap_or_default(),
        end_kpi: closing.get(&want).cloned().unwrap_or_default(),
        previous,
        counts,
        iters: iters.remove(&want).unwrap_or_default(),
    })
}

pub(super) fn current_round(world: &World) -> Result<Logged, MedhaError> {
    if world.contract.round < 1 {
        return Err(MedhaError::Usage("no round has been started".to_owned()));
    }
    read_log(&world.log, world.contract.round).ok_or_else(|| {
        MedhaError::Usage(format!(
            "{} has no **Round:** line for round {}",
            world.log.display(),
            world.contract.round
        ))
    })
}

fn parse_stamp(text: &str) -> Result<NaiveDateTime, MedhaError> {
    NaiveDateTime::parse_from_str(text, clock::FORMAT)
        .map_err(|_| MedhaError::Contract(format!("cannot read the time {text:?}")))
}

pub(super) fn round_wall(logged: &Logged, now: &str) -> Result<i64, MedhaError> {
    let end = if logged.end.is_empty() {
        now
    } else {
        &logged.end
    };
    let start = parse_stamp(&logged.start)?;
    let end = parse_stamp(end)?;
    Ok(end.signed_duration_since(start).num_seconds())
}

pub(super) fn status(log: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(log) else {
        return String::new();
    };
    let mut order: Vec<u64> = Vec::new();
    let mut lines: HashMap<u64, String> = HashMap::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let fields: Vec<&str> = line.split(" · ").collect();
        let head: Vec<&str> = fields
            .first()
            .copied()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        let Some(marker) = head.first() else {
            continue;
        };
        let Some(round) = head.get(1).and_then(|text| text.parse::<u64>().ok()) else {
            continue;
        };
        match *marker {
            "**Round:**" => {
                if !fields
                    .get(1)
                    .is_some_and(|text| text.starts_with("started "))
                {
                    continue;
                }
                if !lines.contains_key(&round) {
                    order.push(round);
                }
                lines.insert(
                    round,
                    format!("incomplete · {}", fields.get(2).copied().unwrap_or("")),
                );
            }
            "**Round-end:**" => {
                lines.insert(
                    round,
                    format!(
                        "{} · {} · {}",
                        fields.get(1).copied().unwrap_or(""),
                        fields.get(2).copied().unwrap_or(""),
                        fields.get(3).copied().unwrap_or("")
                    ),
                );
            }
            _ => {}
        }
    }
    let mut out = String::new();
    for round in order {
        out.push_str(&format!(
            "round {round} · {}\n",
            lines.get(&round).map_or("", String::as_str)
        ));
    }
    out
}
