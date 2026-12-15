use std::path::Path;

use crate::error::MedhaError;
use crate::verbs::done::sha_of;

use super::Refusal;

pub(super) fn baseline_refusal(
    file: &Path,
    slug: &str,
    baseline: &str,
    run: Option<&str>,
) -> Option<Refusal> {
    if baseline.is_empty() {
        return Some(Refusal {
            err: MedhaError::Verification(format!("checks-fail-first: {slug} has no baseline")),
            body: format!(
                "checks-fail-first: {slug} has no baseline\n  \
                 medha start writes it before the work; for one already under way:\n  \
                 medha start {} {slug} --resume --no-baseline \"<reason>\"\n",
                file.display()
            ),
        });
    }
    if let Some(why) = baseline.strip_prefix("skipped · ") {
        let why = why.split(" · ").next().unwrap_or(why);
        return Some(Refusal {
            err: MedhaError::Verification(format!(
                "checks-fail-first: {slug}'s baseline was skipped ({why})"
            )),
            body: format!(
                "checks-fail-first: {slug}'s baseline was skipped ({why}): that is a tool failure, not a decision\n  \
                 fix it and start again with --resume, or a person waives it:\n  \
                 medha start {} {slug} --resume --no-baseline \"<reason>\"\n",
                file.display()
            ),
        });
    }
    let base_sha = baseline
        .strip_prefix("red · ")
        .and_then(|rest| rest.split(" · ").nth(1))?;
    if base_sha == "no-git" {
        return None;
    }
    let pass = run.and_then(sha_of);
    if pass.is_some_and(|sha| !sha.starts_with(base_sha) && !base_sha.starts_with(sha)) {
        return None;
    }
    let said = pass.unwrap_or("with no sha").to_owned();
    Some(Refusal {
        err: MedhaError::Refusal(format!(
            "checks-fail-first: {slug} was red at {base_sha} and its pass is stamped {said}"
        )),
        body: format!(
            "checks-fail-first: {slug} was red at {base_sha} and its pass is stamped {said}\n  \
             commit the work, then run medha verify {} {slug} again\n",
            file.display()
        ),
    })
}
