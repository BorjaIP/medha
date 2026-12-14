use std::ffi::OsString;
use std::path::Path;

use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, TaskBlock};
use crate::verbs::findings::prs_in_task;
use crate::verbs::queue::{PrState, gh_pr};

use super::git::{note_repo, on_main};

fn hash_mentions(text: &str, number: u64) -> bool {
    let tag = format!("#{number}");
    text.match_indices(&tag).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + tag.len()..].chars().next();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
            && !after.is_some_and(char::is_alphanumeric)
    })
}

fn names_pr(task: &TaskBlock, number: u64) -> bool {
    prs_in_task(task).contains(&number)
        || [BlockKind::Run, BlockKind::Trace, BlockKind::Note]
            .iter()
            .any(|kind| {
                task.blocks_of(kind)
                    .any(|block| hash_mentions(&block.value, number))
            })
}

pub(super) fn proof(
    doc: &Document,
    slug: &str,
    project_dir: &Path,
    number: u64,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<String, MedhaError> {
    let refuse = |why: String| MedhaError::Refusal(format!("refusing: {slug}: {why}"));
    if !names_pr(doc.require_task(slug)?, number) {
        return Err(refuse(format!(
            "its Run, Trace and Note lines do not name PR #{number}"
        )));
    }
    let Some(repo) = note_repo(project_dir, doc, env) else {
        return Err(refuse(
            "the repository is not on this machine, so nothing can prove the merge".to_owned(),
        ));
    };
    match gh_pr(&repo, number) {
        PrState::Merged {
            commit: Some(oid), ..
        } if on_main(&repo, &oid) => Ok(oid),
        PrState::Merged {
            commit: Some(oid), ..
        } => Err(refuse(format!(
            "PR #{number} merged as {oid}, which is not an ancestor of origin/main here (git fetch origin)"
        ))),
        PrState::Merged { commit: None, .. } => {
            Err(refuse(format!("PR #{number} names no merge commit")))
        }
        PrState::Open { state, .. } => Err(refuse(format!("PR #{number} is {state}, not MERGED"))),
        PrState::Unasked(why) => Err(refuse(format!("cannot ask about PR #{number}: {why}"))),
    }
}

pub(super) fn mark_run(doc: &mut Document, slug: &str, now: &str) -> Result<(), MedhaError> {
    let run = doc
        .require_task(slug)?
        .last_block(&BlockKind::Run)
        .map(|block| block.value.clone());
    let marked = match run {
        Some(run) => format!("{run} · receipt none · landed"),
        None => format!("ended {now} · receipt none · landed"),
    };
    doc.upsert_last_block(slug, BlockKind::Run, &marked)?;
    Ok(())
}
