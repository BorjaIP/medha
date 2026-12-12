//! The close gate: which pull requests a task names, and which of their findings
//! nothing answered.

use std::path::{Path, PathBuf};

use crate::error::MedhaError;
use crate::ledger::{BlockKind, TaskBlock};
use crate::verbs::io_failure;

use super::comment::{disposition_ok, rows_of};

/// A finding that reached a close with nothing answering it.
pub(crate) struct Open {
    pub pr: u64,
    pub id: String,
    pub text: String,
    pub malformed: bool,
}

impl Open {
    /// The refusal a close prints, naming the id and the text.
    pub(crate) fn sentence(&self) -> String {
        if self.malformed {
            format!(
                "refusing: PR #{} finding {} answers with neither 'fixed by <sha>' nor \
                 'refused: <one line>': {}",
                self.pr, self.id, self.text
            )
        } else {
            format!(
                "refusing: PR #{} finding {} was never answered: {}",
                self.pr, self.id, self.text
            )
        }
    }
}

pub(crate) fn file_of(project_dir: &Path, pr: u64) -> PathBuf {
    project_dir.join(".medha").join(format!("findings-{pr}.md"))
}

fn number_at(text: &str, mut at: usize) -> Option<u64> {
    let bytes = text.as_bytes();
    while at < bytes.len() && matches!(bytes[at], b'[' | b' ') {
        at += 1;
    }
    let start = at;
    while at < bytes.len() && bytes[at].is_ascii_digit() {
        at += 1;
    }
    if at == start {
        return None;
    }
    text[start..at].parse().ok()
}

/// `#7` or `[#7]` right after `pr`, with the `#` required: a bare word is not a
/// pull request.
fn number_after_pr(text: &str, mut at: usize) -> Option<u64> {
    let bytes = text.as_bytes();
    if bytes.get(at) != Some(&b' ') {
        return None;
    }
    at += 1;
    if bytes.get(at) == Some(&b'[') {
        at += 1;
    }
    if bytes.get(at) != Some(&b'#') {
        return None;
    }
    number_at(text, at + 1)
}

/// The pull requests a line names: `PR #7`, `PR [#7]` or `.../pull/7`.
pub(crate) fn pr_numbers(text: &str) -> Vec<u64> {
    let lower = text.to_lowercase();
    let bytes = lower.as_bytes();
    let mut out = Vec::new();
    for (at, _) in lower.match_indices("/pull/") {
        if let Some(number) = number_at(&lower, at + 6)
            && !out.contains(&number)
        {
            out.push(number);
        }
    }
    for (at, _) in lower.match_indices("pr") {
        if at > 0 && bytes[at - 1].is_ascii_alphanumeric() {
            continue;
        }
        if let Some(number) = number_after_pr(&lower, at + 2)
            && !out.contains(&number)
        {
            out.push(number);
        }
    }
    out
}

/// The pull requests a task's Run, Trace and Note lines name.
pub(crate) fn prs_in_task(task: &TaskBlock) -> Vec<u64> {
    let mut out = Vec::new();
    for kind in [BlockKind::Run, BlockKind::Trace, BlockKind::Note] {
        for block in task.blocks_of(&kind) {
            for number in pr_numbers(&block.value) {
                if !out.contains(&number) {
                    out.push(number);
                }
            }
        }
    }
    out
}

/// The first finding of these pull requests that no line answers.
///
/// # Errors
/// [`MedhaError::Failure`] when a findings file exists and cannot be read.
pub(crate) fn open_in(project_dir: &Path, prs: &[u64]) -> Result<Option<Open>, MedhaError> {
    for pr in prs {
        let path = file_of(project_dir, *pr);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(io_failure(&path, &err)),
        };
        let text = String::from_utf8_lossy(&bytes);
        for row in rows_of(&text) {
            match row.disposition {
                None => {
                    return Ok(Some(Open {
                        pr: *pr,
                        id: row.id,
                        text: row.text,
                        malformed: false,
                    }));
                }
                Some(raw) if !disposition_ok(&raw) => {
                    return Ok(Some(Open {
                        pr: *pr,
                        id: row.id,
                        text: row.text,
                        malformed: true,
                    }));
                }
                Some(_) => {}
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pull_request_is_named_by_three_shapes() {
        assert_eq!(pr_numbers("PR #7 and PR [#8]"), vec![7, 8]);
        assert_eq!(
            pr_numbers("[#77](https://github.com/BorjaIP/medha/pull/77)"),
            vec![77]
        );
        assert!(pr_numbers("no pull request here").is_empty());
    }
}
