use std::path::{Path, PathBuf};

use crate::ledger::Document;
use crate::verbs::{frontmatter_value, git_output, run_dir};

/// The ` · checkout:` suffix: the tree the runner stood in, when it is the project's
/// `repo:` or a worktree of it. A run started in a tree the project never named carries
/// no token at all, so `medha verify` keeps judging `repo:`: a checkout of some other
/// repository says nothing about this task, and judging it would bless the wrong code.
pub(super) fn checkout_token(project_dir: &Path, doc: &Document) -> String {
    let declared = frontmatter_value(doc, "repo").is_some_and(|repo| !repo.is_empty());
    let repo = run_dir(project_dir, doc);
    let same = match (common_dir(Path::new(".")), common_dir(&repo)) {
        (Some(here), Some(theirs)) => here == theirs,
        _ => false,
    };
    if !declared || !same {
        return String::new();
    }
    git_output(Path::new("."), &["rev-parse", "--show-toplevel"])
        .map(|top| format!(" · checkout:{top}"))
        .unwrap_or_default()
}

/// The git directory `dir` shares with every worktree of its repository, so a worktree
/// and its main checkout compare equal and two unrelated repositories do not.
fn common_dir(dir: &Path) -> Option<PathBuf> {
    let raw = git_output(dir, &["rev-parse", "--git-common-dir"])?;
    let path = Path::new(&raw);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    };
    std::fs::canonicalize(path).ok()
}
