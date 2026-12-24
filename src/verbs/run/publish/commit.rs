use crate::verbs::run::fault::{Fail, fail};
use crate::verbs::run::select::Pick;
use crate::worktree::{self, Worktree};

pub(super) fn commit_all(pick: &Pick, tree: &Worktree) -> Result<(), Fail> {
    let git = |args: &[&str]| worktree::git(&tree.path, args).map_err(fail("commit"));
    if git(&["status", "--porcelain"])?.is_empty() {
        return Ok(());
    }
    git(&["add", "--all"])?;
    git(&["commit", "--quiet", "--message", &subject(pick)])?;
    let files = git(&["show", "--name-only", "--format=", "HEAD"])?;
    let listed = files.lines().collect::<Vec<_>>().join(", ");
    eprintln!("medha: {}: committed {listed}", pick.slug);
    Ok(())
}

fn subject(pick: &Pick) -> String {
    let kind = match pick.kind.as_str() {
        "feature" => "feat",
        "fix" => "fix",
        "research" => "docs",
        _ => "chore",
    };
    let title = pick.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let what = if title.is_empty() { &pick.slug } else { &title };
    format!("{kind}({}): {what}", pick.slug)
}
