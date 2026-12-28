use std::path::Path;

use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::worktree::{branch_name, git};

use super::select::{Pick, ordered, pick, same_repo, worktree_path};
use super::worker::Mode;

pub(super) fn resume(
    doc: &Document,
    repo: &Path,
    worker: &(String, String, String),
    report: &mut String,
) -> Result<Option<(Pick, Mode)>, MedhaError> {
    let (slug, phase, base) = worker;
    let task = doc.find_task(slug)?;
    let status = task.and_then(|task| task.status()).unwrap_or("missing");
    if status == "backlog"
        && phase == "prepared"
        && let Some(pick) = ordered(doc).into_iter().find(|pick| pick.slug == *slug)
    {
        return Ok(Some((pick, Mode::Fresh)));
    }
    if status != "in-progress" || matches!(phase.as_str(), "reviewed" | "blocked") {
        report.push_str(&format!("{slug}: skipped ({status})\n"));
        return Ok(None);
    }
    let task = doc.require_task(slug)?;
    let path = worktree_path(repo, slug);
    if !crate::worktree::is_task_slug(slug)
        || !matches!(base.len(), 40 | 64)
        || !base.bytes().all(|b| b.is_ascii_hexdigit())
        || task
            .last_block(&BlockKind::Worktree)
            .is_none_or(|b| Path::new(&b.value) != path)
        || !same_repo(repo, &path)
        || git(&path, &["symbolic-ref", "--short", "HEAD"])? != branch_name(slug)
        || git(&path, &["merge-base", base, "HEAD"])? != *base
    {
        return Err(MedhaError::Refusal(format!(
            "{slug}: the worktree or base no longer matches the interrupted run"
        )));
    }
    let mode = if phase == "paused" || git(&path, &["rev-parse", "HEAD"])? == *base {
        Mode::Relaunch
    } else {
        Mode::Verify
    };
    Ok(Some((pick(doc, task), mode)))
}
