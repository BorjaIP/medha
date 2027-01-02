use std::ffi::OsString;
use std::fs::File;
use std::path::Path;
use std::time::Instant;

use serde_json::json;

use crate::error::MedhaError;
use crate::ledger::checks::{self as grammar, Check, Kind};
use crate::ledger::model::{BlockKind, TaskBlock};
use crate::lock::sha256_hex_32;
use crate::verbs::io_failure;

use super::command::{run_command, timeout_secs};

pub(super) const LEGACY_ID: &str = "command";
pub(super) const SCRIPT_ID: &str = "verify";

pub(super) struct Plan {
    pub(super) checks: Vec<Check>,
    pub(super) digest: String,
    pub(super) contract: String,
    pub(super) legacy: bool,
    pub(super) label: String,
}

pub(super) struct Row {
    pub(super) id: String,
    pub(super) kind: String,
    pub(super) required: bool,
    pub(super) result: &'static str,
    pub(super) seconds: u64,
    pub(super) rc: Option<i32>,
    pub(super) log: Option<String>,
    pub(super) why: Option<String>,
}

pub(super) struct Outcome {
    pub(super) rows: Vec<Row>,
    pub(super) log: Vec<u8>,
    pub(super) digest: String,
    pub(super) rc: i32,
    pub(super) seconds: u64,
    pub(super) passed: usize,
    pub(super) required: usize,
}

fn usage(why: String) -> MedhaError {
    MedhaError::Usage(format!("verify.md: {why}"))
}

fn single(id: &str, run: &str) -> Check {
    Check {
        id: id.to_owned(),
        kind: Kind::Command,
        title: None,
        required: true,
        timeout: None,
        run: Some(run.to_owned()),
        path: None,
        text: None,
    }
}

pub(super) fn plan(
    text: &str,
    task: &TaskBlock,
    merged: &str,
    script: &str,
) -> Result<Plan, MedhaError> {
    let project = grammar::project_lines(text);
    let legacy = project.is_empty();
    let mut checks = if legacy {
        vec![single(LEGACY_ID, merged)]
    } else {
        let mut parsed = grammar::parse_all(&project).map_err(usage)?;
        if !script.is_empty() {
            parsed.push(single(SCRIPT_ID, script));
        }
        parsed
    };
    let frozen = grammar::task_lines(task);
    checks.extend(grammar::parse_all(&frozen).map_err(usage)?);
    let digest = grammar::digest(&project, &frozen);
    let contract = super::contract::short(&super::contract::canonical(text));
    let label = match (legacy, checks.len()) {
        (true, _) => merged.to_owned(),
        (false, 1) => checks[0].run.clone().unwrap_or_default(),
        (false, n) => format!("{n} checks"),
    };
    Ok(Plan {
        checks,
        digest,
        contract,
        legacy,
        label,
    })
}

#[must_use]
pub(super) fn drift(task: &TaskBlock, digest: &str) -> Option<String> {
    let baseline = task.last_block(&BlockKind::Baseline)?.value.clone();
    let frozen = baseline
        .split(grammar::SEP)
        .find_map(|part| part.trim().strip_prefix("checks:").map(str::to_owned))?;
    (frozen.trim() != digest).then_some(frozen)
}

#[must_use]
pub(super) fn ok(outcome: &Outcome) -> bool {
    outcome.passed == outcome.required
}

#[must_use]
pub(super) fn segment(plan: &Plan, outcome: &Outcome) -> Option<String> {
    (!plan.checks.is_empty()).then(|| format!("{}/{}", outcome.passed, outcome.required))
}

#[must_use]
pub(super) fn skipped(outcome: &Outcome) -> String {
    let mut out = String::new();
    for row in &outcome.rows {
        if let Some(why) = &row.why {
            out.push_str(&format!(
                "check {} ({}): skipped, {why}\n",
                row.id, row.kind
            ));
        }
    }
    out
}

pub(super) fn run(
    plan: &Plan,
    dir: &Path,
    verify_dir: &Path,
    slug: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Outcome, MedhaError> {
    let scratch = verify_dir.join(format!(".{slug}.{}.tmp", std::process::id()));
    let fallback = timeout_secs(env);
    let mut log: Vec<u8> = Vec::new();
    let mut rows = Vec::new();
    let mut rc = 0;
    for check in &plan.checks {
        if check.kind != Kind::Command {
            rows.push(Row {
                id: check.id.clone(),
                kind: check.kind.as_str().to_owned(),
                required: check.required,
                result: "skipped",
                seconds: 0,
                rc: None,
                log: None,
                why: Some(format!("{} checks are not run yet", check.kind.as_str())),
            });
            continue;
        }
        let file = File::create(&scratch).map_err(|err| io_failure(&scratch, &err))?;
        let started = Instant::now();
        let line = check.run.as_deref().unwrap_or_default();
        let ran = run_command(line, dir, file, check.timeout.unwrap_or(fallback));
        let seconds = started.elapsed().as_secs();
        let bytes = std::fs::read(&scratch).map_err(|err| io_failure(&scratch, &err))?;
        let _ = std::fs::remove_file(&scratch);
        let code = ran?;
        log.extend_from_slice(format!("--- check {} ---\n", check.id).as_bytes());
        log.extend_from_slice(&bytes);
        let digest = sha256_hex_32(&bytes);
        if code != 0 && rc == 0 {
            rc = code;
        }
        rows.push(Row {
            id: check.id.clone(),
            kind: check.kind.as_str().to_owned(),
            required: check.required,
            result: if code == 0 { "passed" } else { "failed" },
            seconds,
            rc: Some(code),
            log: Some(digest),
            why: None,
        });
    }
    let required = rows
        .iter()
        .filter(|row| row.required && row.kind == Kind::Command.as_str())
        .count();
    let passed = rows
        .iter()
        .filter(|row| row.required && row.result == "passed")
        .count();
    let seconds = rows.iter().map(|row| row.seconds).sum();
    let digest: String = sha256_hex_32(&log).chars().take(12).collect();
    Ok(Outcome {
        rows,
        log,
        digest,
        rc,
        seconds,
        passed,
        required,
    })
}

#[must_use]
pub(super) fn listing(plan: &Plan) -> Vec<String> {
    plan.checks
        .iter()
        .map(|check| match &check.run {
            Some(run) if check.kind == Kind::Command => format!("{}: {run}", check.id),
            _ => format!("{}: {} (not run yet)", check.id, check.kind.as_str()),
        })
        .collect()
}

#[must_use]
pub(super) fn rows(outcome: &Outcome) -> Vec<serde_json::Value> {
    outcome
        .rows
        .iter()
        .map(|row| {
            let mut evidence = serde_json::Map::new();
            if let Some(rc) = row.rc {
                evidence.insert("rc".to_owned(), rc.into());
            }
            if let Some(log) = &row.log {
                evidence.insert("sha256".to_owned(), log.as_str().into());
            }
            if let Some(why) = &row.why {
                evidence.insert("reason".to_owned(), why.as_str().into());
            }
            json!({
                "evidence": evidence,
                "id": row.id,
                "kind": row.kind,
                "required": row.required,
                "result": row.result,
                "seconds": row.seconds,
            })
        })
        .collect()
}
