use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::ledger::Document;
use crate::verbs::{frontmatter_value, git_output};

use super::runline::hexes_of;

/// The git repository the project's `repo:` names, if it is one on this machine.
pub(super) fn note_repo(
    project_dir: &Path,
    doc: &Document,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    let raw = frontmatter_value(doc, "repo").filter(|raw| !raw.is_empty())?;
    let home = env("HOME").map(PathBuf::from);
    let dir = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.clone()?.join(rest)
    } else {
        let beside = project_dir.join(raw);
        if beside.is_dir() {
            beside
        } else {
            let name = raw.trim_end_matches('/');
            let name = name.strip_suffix(".git").unwrap_or(name);
            let name = name.rsplit('/').next().unwrap_or(name);
            let name = name.rsplit(':').next().unwrap_or(name);
            if name.is_empty() {
                return None;
            }
            let base = env("MEDHA_REPOS")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .or_else(|| home.map(|h| h.join("projects")))?;
            base.join(name)
        }
    };
    git_output(&dir, &["rev-parse", "--git-dir"]).map(|_| dir)
}

pub(crate) fn on_main(repo: &Path, commit: &str) -> bool {
    git_output(
        repo,
        &[
            "merge-base",
            "--is-ancestor",
            &format!("{commit}^{{commit}}"),
            "origin/main",
        ],
    )
    .is_some()
}

/// True when `origin/main` resolves in `repo`. `on_main` fails the same way for
/// "not an ancestor" and for "no such ref", so the caller that has to tell
/// `pending` from `unknown` asks this first.
pub(crate) fn has_origin_main(repo: &Path) -> bool {
    git_output(
        repo,
        &["rev-parse", "--verify", "-q", "origin/main^{commit}"],
    )
    .is_some()
}

/// True when a pass was given on a commit that is no longer the head. A commit
/// that already reached `origin/main` is exempt: the head moving on is then
/// main moving on, not work changing under its verdict.
pub(crate) fn verdict_is_stale(repo: &Path, sha: &str, trace: &str) -> bool {
    if sha.is_empty() {
        return false;
    }
    let Some(head) = git_output(repo, &["rev-parse", "HEAD"]) else {
        return false;
    };
    if std::iter::once(sha)
        .chain(hexes_of(trace))
        .any(|commit| on_main(repo, commit))
    {
        return false;
    }
    let full = git_output(
        repo,
        &["rev-parse", "--verify", "-q", &format!("{sha}^{{commit}}")],
    )
    .unwrap_or_default();
    full != head
}
