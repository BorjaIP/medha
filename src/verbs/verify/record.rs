use std::ffi::OsString;
use std::path::Path;

use crate::atomic::write_atomic;
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::verbs::{commit, read_snapshot, stamp};

use super::receipt::{with_ended, without_receipt};
use super::trace::Run as TraceRun;

pub(super) struct Record<'a> {
    pub(super) file: &'a Path,
    pub(super) project_dir: &'a Path,
    pub(super) verify_dir: &'a Path,
    pub(super) verify_md: &'a Path,
    pub(super) slug: &'a str,
    pub(super) command_line: &'a str,
    pub(super) rc: i32,
    pub(super) seconds: u64,
    pub(super) log_bytes: &'a [u8],
    pub(super) sha_token: &'a str,
    pub(super) digest: &'a str,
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
        command_line,
        rc,
        seconds,
        log_bytes,
        sha_token,
        digest,
        outcome,
        receipt,
    } = *record;
    let options = LockOptions::from_env(env, wait)?;
    let _guard = lock::acquire_with(project_dir, &options, env)?;
    let log_path = verify_dir.join(format!("{slug}.log"));
    write_atomic(&log_path, log_bytes)?;
    let ended = stamp(clock);
    super::trace::append(
        verify_md,
        &TraceRun {
            ts: &ended,
            slug,
            command: command_line,
            rc,
            seconds,
            sha_token,
            digest,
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
