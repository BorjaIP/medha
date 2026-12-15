use std::path::Path;

use crate::verbs::git_output;
use crate::verbs::queue::{PrState, gh_pr, prs_of};

pub fn foreign_sha(repo: &Path, sha: &str, trace: &str) -> Option<String> {
    let prs = prs_of(trace);
    if sha.is_empty() || prs.is_empty() {
        return None;
    }
    let mut answered = None;
    for number in prs {
        match gh_pr(repo, number) {
            PrState::Unasked(_) => continue,
            PrState::Merged { commit, head } => {
                answered.get_or_insert(number);
                if admits(repo, sha, commit.as_deref(), head.as_deref()) {
                    return None;
                }
            }
            PrState::Open { head, .. } => {
                answered.get_or_insert(number);
                if admits(repo, sha, None, head.as_deref()) {
                    return None;
                }
            }
        }
    }
    answered.map(|number| {
        format!(
            "the pass at {sha} is not PR #{number}'s merge, its head, or a commit the head contains"
        )
    })
}

fn admits(repo: &Path, sha: &str, merge: Option<&str>, head: Option<&str>) -> bool {
    let merge = merge.filter(|commit| !commit.is_empty());
    let head = head.filter(|commit| !commit.is_empty());
    merge.is_some_and(|commit| same(commit, sha))
        || head.is_some_and(|commit| same(commit, sha) || holds(repo, sha, commit))
}

fn same(one: &str, other: &str) -> bool {
    !one.is_empty() && !other.is_empty() && (one.starts_with(other) || other.starts_with(one))
}

fn holds(repo: &Path, ancestor: &str, of: &str) -> bool {
    git_output(
        repo,
        &[
            "merge-base",
            "--is-ancestor",
            &format!("{ancestor}^{{commit}}"),
            &format!("{of}^{{commit}}"),
        ],
    )
    .is_some()
}
