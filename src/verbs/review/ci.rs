use std::path::Path;

use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, TaskBlock};
use crate::verbs::pr::view;
use crate::verbs::verify::{with_ended, without_receipt};
use crate::verbs::{block_of, r#loop, outcome_in};

pub(crate) fn protected(repo: &Path) -> Result<String, MedhaError> {
    let details = view(
        repo,
        &["repo", "view", "--json", "nameWithOwner,defaultBranchRef"],
    );
    let missing = || {
        MedhaError::Contract("verify: ci needs required status checks on the protected default branch; check branch protection and gh permissions".to_owned())
    };
    let name = details["nameWithOwner"].as_str().ok_or_else(missing)?;
    let base = details["defaultBranchRef"]["name"]
        .as_str()
        .ok_or_else(missing)?;
    let branch = base.replace('/', "%2F");
    let path = format!("repos/{name}/branches/{branch}/protection/required_status_checks");
    let rules = view(repo, &["api", &path]);
    for key in ["contexts", "checks"] {
        if rules[key].as_array().is_some_and(|items| {
            items.iter().any(|item| {
                item.as_str()
                    .or_else(|| item["context"].as_str())
                    .is_some_and(|s| !s.is_empty())
            })
        }) {
            return Ok(base.to_owned());
        }
    }
    Err(missing())
}

pub(crate) fn published(line: &str) -> Result<String, String> {
    let url = line
        .strip_suffix(" · auto-merge armed")
        .ok_or_else(|| format!("left behind: PR {line}"))?;
    let (_, number) = url
        .rsplit_once("/pull/")
        .ok_or_else(|| format!("invalid PR URL: {url}"))?;
    Ok(format!("PR #{number} {url}"))
}

fn named(trace: &str) -> Option<(u64, &str)> {
    let pr = trace.split(" · ").next()?.strip_prefix("PR #")?;
    let (number, url) = pr.split_once(' ')?;
    let n = number.parse::<u64>().ok()?;
    (n > 0 && url.ends_with(&format!("/pull/{n}"))).then_some((n, url))
}

pub(crate) fn receipt(task: &TaskBlock) -> Option<&str> {
    let run = &task.last_block(&BlockKind::Run)?.value;
    let (_, pr) = run.rsplit_once(" · outcome ci · ")?;
    named(pr)?;
    block_of(task, &BlockKind::Trace)
        .split(" · ")
        .any(|part| part == pr)
        .then_some(pr)
}

pub(super) fn prepare(
    project: &Path,
    repo: Option<&Path>,
    task: &TaskBlock,
    trace: Option<&str>,
    now: &str,
) -> Result<Option<String>, MedhaError> {
    let run = task
        .last_block(&BlockKind::Run)
        .map_or("", |block| block.value.as_str());
    if !r#loop::verify_ci(project)? {
        return Ok(None);
    }
    let invalid = || {
        MedhaError::Refusal(
            "verify: ci requires PR #N <url> of this repository on the default branch".to_owned(),
        )
    };
    let repo = repo.ok_or_else(invalid)?;
    let trace = trace.unwrap_or_else(|| block_of(task, &BlockKind::Trace));
    let (number, url) = named(trace).ok_or_else(invalid)?;
    let pr = format!("PR #{number} {url}");
    if outcome_in(run) == Some("ci") && !run.ends_with(&format!(" · outcome ci · {pr}")) {
        return Err(invalid());
    }
    let branch = protected(repo)?;
    let target = view(
        repo,
        &[
            "pr",
            "view",
            &number.to_string(),
            "--json",
            "url,baseRefName",
        ],
    );
    if target["url"] != url || target["baseRefName"] != branch {
        return Err(invalid());
    }
    let start = without_receipt(run);
    Ok(Some(with_ended(
        &format!("{start} · outcome ci · {pr}"),
        now,
    )))
}

pub(super) fn stamp(doc: &mut Document, slug: &str, ci: Option<&str>) -> Result<(), MedhaError> {
    if let Some(line) = ci {
        doc.upsert_last_block(slug, BlockKind::Run, line)?;
    }
    doc.set_status(slug, "review")?;
    Ok(())
}
