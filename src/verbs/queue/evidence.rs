use std::path::Path;

use crate::verbs::done::{hexes_of, on_main, verdict_is_stale};
use crate::verbs::git_output;

use super::model::{Class, Row};
use super::prs::{PrState, Prs, pr_state};

/// What the row's own evidence proves: a sha on `origin/main`, or a merged pull request.
#[derive(Default)]
pub(super) struct Evidence {
    /// `sha <hex>` or `PR #<n>` when something proved it landed.
    pub(super) proof: String,
    /// Every candidate that did not, worded for a refusal.
    pub(super) tried: String,
    /// The candidates as the row cites them, worded for a refusal.
    pub(super) cited: String,
    /// A cited sha is no object in this repository: the citation cannot be placed at all.
    pub(super) unknown_sha: bool,
    /// A cited pull request could not be asked, so nothing was learned about it.
    pub(super) unasked_pr: bool,
}

pub(super) fn evidence(repo: &Path, row: &Row, prs: &mut Prs) -> Evidence {
    let mut out = Evidence::default();
    let mut shas: Vec<&str> = Vec::new();
    if !row.sha.is_empty() {
        shas.push(&row.sha);
    }
    for hex in hexes_of(&row.trace) {
        if !shas.contains(&hex) {
            shas.push(hex);
        }
    }
    let mut cited: Vec<String> = shas.iter().map(|sha| format!("sha {sha}")).collect();
    cited.extend(row.prs.iter().map(|number| format!("PR #{number}")));
    out.cited = cited.join(" and ");
    let mut tried: Vec<String> = Vec::new();
    for sha in &shas {
        if out.proof.is_empty() && on_main(repo, sha) {
            out.proof = format!("sha {sha}");
        } else if out.proof.is_empty() {
            if at_hand(repo, sha) {
                tried.push(format!("sha {sha}: not an ancestor of origin/main"));
            } else {
                out.unknown_sha = true;
                tried.push(format!("sha {sha}: not in this repository"));
            }
        }
    }
    for number in &row.prs {
        if !out.proof.is_empty() {
            break;
        }
        match pr_state(repo, *number, prs) {
            PrState::Merged(commit) => match commit {
                Some(oid) if at_hand(repo, &oid) && !on_main(repo, &oid) => tried.push(format!(
                    "PR #{number}: MERGED, but {oid} is not an ancestor of origin/main"
                )),
                _ => out.proof = format!("PR #{number}"),
            },
            PrState::Open(why) => tried.push(format!("PR #{number}: {why}")),
            PrState::Unasked(why) => {
                out.unasked_pr = true;
                tried.push(format!("PR #{number}: {why}"));
            }
        }
    }
    out.tried = tried.join(" · ");
    out
}

/// True when the commit object is here, so asking whether it is an ancestor means something.
pub(super) fn at_hand(repo: &Path, commit: &str) -> bool {
    git_output(repo, &["cat-file", "-e", &format!("{commit}^{{commit}}")]).is_some()
}

/// Where the check for a commit can run: the project's repository, if it is on this
/// machine and it has an `origin/main` to compare against.
#[derive(Clone, Copy)]
pub(super) enum Remote<'a> {
    Main(&'a Path),
    NoRepo,
    NoMain,
}

#[derive(Clone, Copy)]
pub(super) enum Place {
    Landed,
    Pending,
    Unknown,
}

impl Place {
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Landed => "landed",
            Self::Pending => "pending",
            Self::Unknown => "unknown",
        }
    }
}

pub(super) struct Closed {
    pub(super) project: String,
    pub(super) slug: String,
    pub(super) place: Place,
    pub(super) detail: String,
}

pub(super) fn closed_of(project: &str, remote: Remote<'_>, row: Row, prs: &mut Prs) -> Closed {
    let (place, detail) = match remote {
        _ if row.sha.is_empty() && row.prs.is_empty() && hexes_of(&row.trace).is_empty() => {
            (Place::Pending, "no sha".to_owned())
        }
        Remote::NoRepo => (Place::Unknown, "no repo".to_owned()),
        Remote::NoMain => (Place::Unknown, "no origin/main".to_owned()),
        Remote::Main(repo) => {
            let proof = evidence(repo, &row, prs);
            if !proof.proof.is_empty() {
                (Place::Landed, proof.proof)
            } else if !row.sha.is_empty() {
                (Place::Pending, format!("sha {}", row.sha))
            } else if !proof.tried.is_empty() {
                (Place::Pending, proof.tried)
            } else {
                (Place::Pending, "no sha".to_owned())
            }
        }
    };
    Closed {
        project: project.to_owned(),
        slug: row.slug,
        place,
        detail,
    }
}

pub(super) fn closed_section(out: &mut String, closed: &[Closed]) {
    if closed.is_empty() {
        return;
    }
    out.push_str("\nclosed\n");
    for entry in closed {
        out.push_str(&format!(
            "  {} · {} · {} · {}\n",
            entry.project,
            entry.slug,
            entry.place.word(),
            entry.detail
        ));
    }
}

impl Row {
    pub(super) fn evidence(&self) -> String {
        let mut evidence = match (self.trace.is_empty(), self.stamp.is_empty()) {
            (false, false) => format!("{} · verified {}", self.trace, self.stamp),
            (false, true) => self.trace.clone(),
            (true, false) => format!("verified {}", self.stamp),
            (true, true) => String::new(),
        };
        if !self.sha.is_empty() {
            if !evidence.is_empty() {
                evidence.push_str(" · ");
            }
            evidence.push_str(&format!("sha {}", self.sha));
        }
        if evidence.is_empty() {
            "no evidence yet".to_owned()
        } else {
            evidence
        }
    }
}

pub(super) fn cheap_path(path: &str) -> bool {
    path.starts_with("docs/")
        || path.ends_with(".md")
        || path.starts_with("tests/")
        || path.starts_with("CHANGELOG")
}

pub(super) fn classify(repo: Option<&Path>, row: &Row, prs: &mut Prs) -> Class {
    let mut class = Class::default();
    let Some(repo) = repo else {
        return class;
    };
    class.name = Some("inspect");
    let proof = evidence(repo, row, prs);
    class.cited = proof.cited;
    class.tried = proof.tried;
    class.proof = proof.proof;
    class.refuted = proof.unknown_sha || proof.unasked_pr;
    if matches!(row.outcome, Some("failed" | "budget-stop" | "aborted")) {
        return class;
    }
    if !class.proof.is_empty() {
        class.name = Some("merged");
        return class;
    }
    if row.outcome != Some("passed") {
        return class;
    }
    if verdict_is_stale(repo, &row.sha, &row.trace) {
        class.stale = true;
        return class;
    }
    if row.sha.is_empty() {
        return class;
    }
    if let Some(paths) = git_output(repo, &["diff", "--name-only", "origin/main...HEAD"])
        && !paths.is_empty()
        && paths.lines().all(cheap_path)
    {
        class.name = Some("reversible");
    }
    class
}
