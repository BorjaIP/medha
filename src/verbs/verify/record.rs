use std::ffi::OsString;
use std::path::Path;

use serde_json::json;

use crate::atomic::write_atomic;
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::verbs::{commit, json_pretty, read_snapshot, stamp};

use super::checks::{self, Outcome};
use super::receipt::{with_ended, without_receipt};
use super::trace::Run as TraceRun;

pub(super) struct Record<'a> {
    pub(super) file: &'a Path,
    pub(super) project_dir: &'a Path,
    pub(super) verify_dir: &'a Path,
    pub(super) verify_md: &'a Path,
    pub(super) slug: &'a str,
    pub(super) label: &'a str,
    pub(super) contract: &'a str,
    pub(super) rc: i32,
    pub(super) seconds: u64,
    pub(super) sha_token: &'a str,
    pub(super) log: &'a Outcome,
    pub(super) outcome: &'a str,
    pub(super) receipt: &'a str,
}

pub(super) fn write(
    record: &Record,
    clock: &dyn Clock,
    wait: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Document, MedhaError> {
    let Record {
        file,
        project_dir,
        verify_dir,
        verify_md,
        slug,
        label,
        contract,
        rc,
        seconds,
        sha_token,
        log,
        outcome,
        receipt,
    } = *record;
    let options = LockOptions::from_env(env, wait)?;
    let _guard = lock::acquire_with(project_dir, &options, env)?;
    write_atomic(&verify_dir.join(format!("{slug}.log")), &log.log)?;
    write_atomic(
        &verify_dir.join(format!("{slug}.json")),
        json_pretty(&json!({
            "checks": checks::rows(log),
            "contract": contract,
            "slug": slug,
        }))
        .as_bytes(),
    )?;
    let ended = stamp(clock);
    super::trace::append(
        verify_md,
        &TraceRun {
            ts: &ended,
            slug,
            label,
            contract,
            rc,
            seconds,
            sha_token,
            digest: &log.digest,
            outcome,
        },
    )?;
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let run_value = doc
        .require_task(slug)?
        .last_block(&BlockKind::Run)
        .map(|block| without_receipt(&block.value));
    match run_value {
        Some(run) => {
            let line = with_ended(&format!("{run} · outcome {outcome}{receipt}"), &ended);
            doc.upsert_last_block(slug, BlockKind::Run, &line)?;
        }
        None => {
            let line = with_ended(
                &format!("verified {ended} · outcome {outcome}{receipt}"),
                &ended,
            );
            doc.append_block(slug, BlockKind::Run, &line)?;
        }
    }
    commit(file, doc.render_bytes(), Some(&before))?;
    Ok(doc)
}
