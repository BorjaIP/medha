use crate::verbs::pr;
use crate::worktree::{self, Worktree};

use super::fault::{Fail, broke, fail, judged, tag};
use super::select::Pick;
use super::text::pr_args;
use super::worker::Ctx;

mod commit;

pub(super) fn require_commit(
    ctx: &Ctx,
    pick: &Pick,
    tree: &Worktree,
    before: &str,
) -> Result<(), Fail> {
    if ctx.args.commit {
        commit::commit_all(pick, tree)?;
    }
    let range = format!("{before}..HEAD");
    let commits = worktree::git(&tree.path, &["rev-list", "-1", &range]).map_err(fail("git"))?;
    if commits.is_empty() {
        let why = uncommitted(tree)?.map_or_else(String::new, |why| format!(": {why}"));
        return Err(Fail::Task(format!("no-commit{why}")));
    }
    Ok(())
}

fn uncommitted(tree: &Worktree) -> Result<Option<String>, Fail> {
    let status = worktree::git(
        &tree.path,
        &["status", "--porcelain", "--untracked-files=all"],
    )
    .map_err(fail("git"))?;
    let names: Vec<&str> = status.lines().filter_map(|line| line.get(3..)).collect();
    if names.is_empty() {
        return Ok(None);
    }
    let shown = names.iter().take(5).copied().collect::<Vec<_>>().join(", ");
    let more = names.len().saturating_sub(5);
    let tail = if more > 0 {
        format!(" (+{more} more)")
    } else {
        String::new()
    };
    Ok(Some(format!(
        "uncommitted changes the PR would not carry: {shown}{tail}"
    )))
}

pub(super) fn publish(ctx: &Ctx, pick: &Pick, tree: &Worktree, sha: &str) -> Result<String, Fail> {
    if let Some(why) = uncommitted(tree)? {
        return Err(Fail::Task(why));
    }
    if ctx.args.no_pr {
        return Ok(format!("commit {sha}"));
    }
    super::retry::refs(ctx, || {
        worktree::git(&tree.path, &["push", "-u", "origin", &tree.branch])
    })
    .map_err(fail("push"))?;
    let pushed = format!("left behind: branch {} pushed to origin", tree.branch);
    ctx.phase(pick, "pushed", 0, "")
        .map_err(|err| tag(broke("journal")(err), &pushed))?;
    let args = pr_args(ctx, pick, sha).map_err(|failure| tag(failure, &pushed))?;
    let opened =
        judged(pr::run_in(&args, &tree.path), "pr").map_err(|failure| tag(failure, &pushed))?;
    let trace = match opened.stdout.lines().find(|line| !line.trim().is_empty()) {
        Some(line) if ctx.base.ci => {
            crate::verbs::review::ci::published(line).map_err(Fail::Task)?
        }
        Some(url) => format!("PR {}", url.trim()),
        None => "PR opened".to_owned(),
    };
    let orphan = format!("left behind: {trace} on branch {}", tree.branch);
    ctx.phase(pick, "pr", 0, "")
        .map_err(|err| tag(broke("journal")(err), &orphan))?;
    Ok(trace)
}
