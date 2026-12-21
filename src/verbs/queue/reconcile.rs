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
        let oid = view["mergeCommit"]["oid"].as_str()?;
        let title = one_line(view["title"].as_str()?, true);
        (view["state"] == "MERGED"
            && !title.is_empty()
            && !oid.is_empty()
            && oid.bytes().all(|b| b.is_ascii_hexdigit())
            && on_main(repo, oid))
        .then(|| format!("PR #{number}: {title}"))
    })
}

pub(super) fn permits_close(doc: &Document) -> bool {
    let Some(front) = doc.frontmatter().filter(|f| f.close_line.is_some()) else {
        return false;
    };
    let mut keys = front.fields.iter().filter(|field| field.key == "close");
    keys.next().is_some_and(|field| field.value == "merged") && keys.next().is_none()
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
