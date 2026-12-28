use std::path::Path;

use crate::budget::usd;
use crate::error::MedhaError;
use crate::paths::state_file;

use super::contract::{Contract, contract};
use super::frontmatter::key_at;
use super::log::{Logged, read_log};

fn declared(dir: &Path, tokens: bool) -> Result<Option<Contract>, MedhaError> {
    let path = dir.join("loop.md");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(crate::verbs::io_failure(&path, &err)),
    };
    if !text
        .lines()
        .skip(1)
        .take_while(|line| line.trim_end() != "---")
        .any(|line| match key_at(line, true) {
            Some(("usd", _)) => true,
            Some(("tokens", _)) => tokens,
            _ => false,
        })
    {
        return Ok(None);
    }
    contract(&path, &text).map(Some)
}

pub(crate) fn capped(dir: &Path) -> bool {
    declared(dir, false)
        .ok()
        .flatten()
        .is_some_and(|c| c.cents.is_some())
}

pub(super) fn measure(logged: &Logged, contract: &Contract) -> (String, bool) {
    let Some(cap) = contract.cents else {
        return (String::new(), false);
    };
    (
        usd::detail(logged.cents, cap),
        logged.cents.is_none_or(|used| used >= cap),
    )
}

pub(crate) enum Admission {
    Uncapped,
    Open { tokens_left: u64 },
    Stop(String),
}

pub(crate) fn admission(dir: &Path, tokens: bool) -> Result<Admission, MedhaError> {
    let Some(contract) = declared(dir, tokens)? else {
        return Ok(Admission::Uncapped);
    };
    if contract.round == 0 || (!tokens && contract.cents.is_none()) {
        return Ok(Admission::Uncapped);
    }
    let path = state_file(dir, "loop-log.md");
    let logged = read_log(&path, contract.round).ok_or_else(|| {
        MedhaError::Usage(format!(
            "{} has no **Round:** line for round {}",
            path.display(),
            contract.round
        ))
    })?;
    if !logged.end.is_empty() {
        return Ok(Admission::Uncapped);
    }
    let (detail, stop) = measure(&logged, &contract);
    Ok(if stop {
        Admission::Stop(detail)
    } else {
        let tokens_left = logged.tokens.map_or(0, |spent| {
            contract.tokens.saturating_sub(spent.ceil() as u64)
        });
        Admission::Open { tokens_left }
    })
}

pub(crate) fn stop(dir: &Path) -> Result<Option<String>, MedhaError> {
    Ok(match admission(dir, false)? {
        Admission::Stop(detail) => Some(detail),
        _ => None,
    })
}
