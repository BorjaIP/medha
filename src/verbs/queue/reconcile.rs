use std::ffi::OsString;
use std::path::Path;

use crate::cli::Cli;
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::done::on_main;
use crate::verbs::{VerbOutput, block_of, one_line};

use super::accept::accept_merged;
use super::model::Ctx;
use super::prs::{prs_of, view_pr};

pub(crate) fn reconcile(
    cli: &Cli,
    vault: &Path,
    project: &str,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let ctx = Ctx {
        cli,
        vault: vault.to_owned(),
        clock,
        env,
        wait: 0,
        from_run: true,
    };
    accept_merged(&ctx, project, true, "")
}

fn trace_pr(trace: &str) -> impl Iterator<Item = u64> + '_ {
    let words = trace.split_whitespace();
    words
        .clone()
        .zip(words.skip(1))
        .filter_map(|(label, value)| {
            if !label.eq_ignore_ascii_case("PR") {
                return None;
            }
            prs_of(&format!("PR {value}")).into_iter().next()
        })
}

pub(super) fn reviews(doc: &Document) -> Vec<String> {
    doc.tasks()
        .iter()
        .filter(|task| {
            task.status() == Some("review")
                && trace_pr(block_of(task, &BlockKind::Trace)).next().is_some()
        })
        .filter_map(|task| task.slug().map(str::to_owned))
        .collect()
}

pub(crate) fn landed_pr(repo: &Path, trace: &str) -> Option<String> {
    trace_pr(trace).find_map(|number| {
        let view = view_pr(repo, number, "state,mergeCommit,title").ok()?;
        merge_proof(repo, number, &view)
    })
}

fn merge_proof(repo: &Path, number: u64, view: &serde_json::Value) -> Option<String> {
    let oid = view["mergeCommit"]["oid"].as_str()?;
    let title = one_line(view["title"].as_str()?, true);
    (view["state"] == "MERGED"
        && !title.is_empty()
        && !oid.is_empty()
        && oid.bytes().all(|b| b.is_ascii_hexdigit())
        && on_main(repo, oid))
    .then(|| format!("PR #{number}: {title}"))
}

pub(super) fn permits_close(doc: &Document) -> bool {
    let Some(front) = doc.frontmatter().filter(|f| f.close_line.is_some()) else {
        return false;
    };
    let mut keys = front.fields.iter().filter(|field| field.key == "close");
    keys.next().is_some_and(|field| field.value == "merged") && keys.next().is_none()
}

fn review_result(repo: &Path, task: &crate::ledger::TaskBlock) -> Result<Option<String>, String> {
    let run = task
        .last_block(&BlockKind::Run)
        .map(|block| block.value.as_str());
    if run.and_then(crate::verbs::outcome_in) != Some("ci") {
        return Ok(landed_pr(repo, block_of(task, &BlockKind::Trace)));
    }
    let Some(pr) = crate::verbs::review::ci::receipt(task) else {
        return Ok(None);
    };
    let Some(n) = trace_pr(pr).next() else {
        return Ok(None);
    };
    let Ok(view) = view_pr(repo, n, "state,mergeCommit,title") else {
        return Ok(None);
    };
    match view["state"].as_str() {
        Some("CLOSED") => return Err(format!("PR #{n} closed unmerged")),
        Some("MERGED") => return Ok(merge_proof(repo, n, &view)),
        Some("OPEN") => {}
        _ => return Ok(None),
    }
    let checks = std::process::Command::new("gh")
        .current_dir(repo)
        .args([
            "pr",
            "checks",
            &n.to_string(),
            "--required",
            "--json",
            "name,bucket",
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .and_then(|out| serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout).ok());
    if let Some(check) = checks
        .as_ref()
        .and_then(|all| all.iter().find(|c| c["bucket"] == "fail"))
    {
        let name = one_line(check["name"].as_str().unwrap_or("unknown"), true);
        return Err(format!("PR #{n} required check failed: {name}"));
    }
    Ok(None)
}

pub(super) fn reconcile_review(
    repo: Option<&Path>,
    doc: &mut Document,
    slug: &str,
    out: &mut String,
) -> Result<Option<String>, MedhaError> {
    let Some(repo) = repo else { return Ok(None) };
    let task = doc.require_task(slug)?;
    if task.status() != Some("review") {
        return Ok(None);
    }
    match review_result(repo, task) {
        Ok(title) => Ok(title),
        Err(reason) => {
            let note = block_of(task, &BlockKind::Note);
            let reason = crate::text_safety::safe_text(&reason);
            let next = if note.is_empty() {
                format!("blocked: {reason}")
            } else {
                format!("{note} · blocked: {reason}")
            };
            doc.set_status(slug, "blocked")?;
            doc.upsert_block(slug, BlockKind::Note, &next)?;
            out.push_str(&format!("{slug}: blocked: {reason}\n"));
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_named_pr_can_authorize_closure() {
        assert_eq!(trace_pr("issue (#2)").next(), None);
        assert_eq!(trace_pr("PR #7").next(), Some(7));
        assert_eq!(
            trace_pr("issue (#2) · PR https://github.com/o/r/pull/8").next(),
            Some(8)
        );
    }

    #[test]
    fn only_a_single_top_level_policy_authorizes_closure() {
        let allows =
            |s: &str| Document::from_bytes(s.as_bytes()).is_ok_and(|doc| permits_close(&doc));
        assert!(!allows("---\n---\nclose: merged\n"));
        assert!(!allows("---\nclose: merged\n"));
        assert!(!allows("---\n  close: merged\n---\n"));
        assert!(!allows("---\nclose: merged\nclose: manual\n---\n"));
        assert!(allows("---\nclose: merged\n---\n"));
    }
}
