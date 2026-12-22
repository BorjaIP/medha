use std::collections::HashSet;
use std::path::Path;

use crate::discovered_limits;
use crate::error::MedhaError;
use crate::loop_contract::{self, Boundary};
use crate::night::{self, Night};

use super::format::{check_gates, digits, scalar, split_kpi};
use super::frontmatter::{Dim, cap, key_at, problem, stage};

pub(super) struct Contract {
    pub(super) round: u64,
    pub(super) kpi: String,
    pub(super) direction: String,
    pub(super) stop: Option<String>,
    pub(super) plateau: Option<u64>,
    pub(super) max_fails: usize,
    pub(super) cents: Option<u64>,
    pub(super) tokens: u64,
    pub(super) wall: u64,
    pub(super) calls: u64,
    pub(super) attempts: u64,
    pub(super) boundaries: Vec<Boundary>,
    pub(super) night: Night,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Body,
    Budget,
    Stages,
}

#[allow(clippy::too_many_lines)]
pub(super) fn contract(path: &Path, text: &str) -> Result<Contract, MedhaError> {
    let fail = |line: usize, message: &str| problem(path, Some(line), message);
    let mut closed = false;
    let mut section = Section::Body;
    let mut seen: HashSet<String> = HashSet::new();
    let mut staged: HashSet<(String, String)> = HashSet::new();
    let mut stages = 0usize;
    let mut round = None;
    let mut kpi = None;
    let mut direction = None;
    let mut stop = None;
    let mut plateau = None;
    let mut max_fails = super::DEFAULT_MAX_FAILS;
    let mut cents = None;
    let mut tokens = None;
    let mut wall = None;
    let mut calls = None;
    let mut attempts = None;
    let mut boundaries = Vec::new();
    let mut night = Night::default();

    for (index, raw) in text.split('\n').enumerate() {
        let line = index + 1;
        if index == 0 {
            if raw != "---" {
                return Err(fail(1, "no frontmatter: loop.md must start with ---"));
            }
            continue;
        }
        let body = raw.strip_suffix('\r').unwrap_or(raw);
        if body.trim_end_matches([' ', '\t']) == "---" {
            closed = true;
            break;
        }
        let trimmed = body.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, rest)) = key_at(body, false) {
            if !matches!(
                key,
                "project"
                    | "milestone"
                    | "round"
                    | "kpi"
                    | "gates"
                    | "budget"
                    | "stages"
                    | "stop"
                    | "plateau"
                    | "max-fails"
                    | "model"
                    | "boundary"
                    | "night"
                    | "night-days"
                    | "night-tasks"
                    | "night-harness"
                    | "night-merge"
                    | "verify"
                    | "close"
                    | "discovered"
                    | "discovered-owner"
            ) {
                return Err(fail(line, &format!("unknown key {key}")));
            }
            if key != "boundary" && !seen.insert(key.to_owned()) {
                return Err(fail(line, &format!("{key} is declared twice")));
            }
            let value = scalar(rest).map_err(|why| fail(line, &why))?;
            section = Section::Body;
            if matches!(key, "budget" | "stages") {
                if !value.is_empty() {
                    return Err(fail(
                        line,
                        &format!("{key}: its entries go on the indented lines below"),
                    ));
                }
                section = if key == "budget" {
                    Section::Budget
                } else {
                    Section::Stages
                };
                continue;
            }
            if value.is_empty() {
                return Err(fail(line, &format!("{key} is empty")));
            }
            match key {
                "round" => {
                    if !digits(&value) || value.len() > 9 {
                        return Err(fail(line, &format!("round: \"{value}\" is not a number")));
                    }
                    round = value.parse::<u64>().ok();
                }
                "kpi" => {
                    let (command, dir) = split_kpi(&value).map_err(|why| fail(line, &why))?;
                    kpi = Some(command);
                    direction = Some(dir);
                }
                "gates" => check_gates(&value).map_err(|why| fail(line, &why))?,
                "verify" => super::verify_mode(&value).map_err(|why| fail(line, why))?,
                "stop" => stop = Some(value),
                "max-fails" => {
                    max_fails = value
                        .parse()
                        .ok()
                        .filter(|n| digits(&value) && *n > 0)
                        .ok_or_else(|| fail(line, "max-fails: expected a positive integer"))?;
                }
                "discovered-owner" if !matches!(value.as_str(), "me" | "agent") => {
                    return Err(fail(line, "discovered-owner: expected me or agent"));
                }
                "plateau" => {
                    plateau = Some(
                        value
                            .parse::<u64>()
                            .ok()
                            .filter(|window| digits(&value) && value.len() <= 9 && *window >= 2)
                            .ok_or_else(|| {
                                fail(
                                    line,
                                    &format!("plateau: \"{value}\" is not an integer >= 2"),
                                )
                            })?,
                    );
                }
                "model" => {
                    crate::budget::parse_default(&value).map_err(|why| fail(line, &why))?;
                }
                "night" => {
                    night.window =
                        Some(night::parse_window(&value).map_err(|why| fail(line, &why))?)
                }
                "night-days" => {
                    night.days = Some(night::parse_days(&value).map_err(|why| fail(line, &why))?)
                }
                "night-tasks" => {
                    night.tasks = Some(night::parse_tasks(&value).map_err(|why| fail(line, &why))?)
                }
                "night-merge" => night.auto_merge = value == "auto",
                "night-harness" => {
                    night.harness = night::parse_harness(&value).map_err(|why| fail(line, &why))?
                }
                "discovered" => {
                    discovered_limits::parse_caps(&value).map_err(|why| fail(line, &why))?;
                }
                "discovered-owner" => {
                    discovered_limits::parse_owner(&value).map_err(|why| fail(line, &why))?;
                }
                "boundary" => {
                    let (text, enforcement) =
                        loop_contract::boundary_entry(&value).map_err(|why| fail(line, &why))?;
                    if !loop_contract::is_known(&enforcement) {
                        return Err(fail(line, &loop_contract::enforcement_error(&enforcement)));
                    }
                    boundaries.push(Boundary {
                        line,
                        text,
                        enforcement,
                    });
                }
                _ => {}
            }
        } else if section != Section::Body {
            let Some((key, rest)) = key_at(body, true) else {
                return Err(fail(line, &format!("cannot read \"{body}\"")));
            };
            let slot = format!(
                "{}.{key}",
                if section == Section::Budget {
                    "budget"
                } else {
                    "stages"
                }
            );
            if !seen.insert(slot.clone()) {
                return Err(fail(line, &format!("{slot} is declared twice")));
            }
            let value = scalar(rest).map_err(|why| fail(line, &why))?;
            if section == Section::Budget {
                match key {
                    "usd" => {
                        let amount = value.strip_suffix("usd").unwrap_or(&value);
                        cents = Some(crate::budget::usd::cap(amount).ok_or_else(|| {
                            fail(line, &format!("budget.usd: cannot read \"{value}\""))
                        })?);
                    }
                    "tokens" => {
                        tokens = Some(cap(path, line, "budget.tokens", Dim::Tokens, &value, "")?)
                    }
                    "wall" => wall = Some(cap(path, line, "budget.wall", Dim::Wall, &value, "")?),
                    "calls" => {
                        calls = Some(cap(path, line, "budget.calls", Dim::Calls, &value, "c")?)
                    }
                    "attempts" => {
                        attempts = Some(cap(
                            path,
                            line,
                            "budget.attempts",
                            Dim::Attempts,
                            &value,
                            "a",
                        )?)
                    }
                    other => return Err(fail(line, &format!("unknown key budget.{other}"))),
                }
            } else {
                if !matches!(key, "plan" | "apply" | "verify") {
                    return Err(fail(line, &format!("unknown key stages.{key}")));
                }
                stage(path, line, key, &value, &mut staged)?;
                stages += 1;
            }
        } else {
            return Err(fail(line, &format!("cannot read \"{body}\"")));
        }
    }

    if !closed {
        return Err(problem(path, None, "the frontmatter is not closed"));
    }
    for key in [
        "project",
        "milestone",
        "round",
        "kpi",
        "gates",
        "budget",
        "stages",
    ] {
        if !seen.contains(key) {
            return Err(problem(path, None, &format!("missing key {key}")));
        }
    }
    for (dim, value) in [
        ("tokens", tokens),
        ("wall", wall),
        ("calls", calls),
        ("attempts", attempts),
    ] {
        if value.is_none() {
            return Err(problem(path, None, &format!("missing key budget.{dim}")));
        }
    }
    if stages == 0 {
        return Err(problem(path, None, "stages is empty"));
    }
    Ok(Contract {
        round: round.unwrap_or(0),
        kpi: kpi.unwrap_or_default(),
        direction: direction.unwrap_or_default(),
        stop,
        plateau,
        max_fails,
        cents,
        tokens: tokens.unwrap_or(0),
        wall: wall.unwrap_or(0),
        calls: calls.unwrap_or(0),
        attempts: attempts.unwrap_or(0),
        boundaries,
        night,
    })
}
