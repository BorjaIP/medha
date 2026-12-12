//! The acceptance command a `verify.md` declares, and whether it may run.

use std::path::{Path, PathBuf};

use crate::ledger::Document;

use super::vault::frontmatter_value;

/// The first `command:` line of a `verify.md` that is not a comment.
///
/// `None` when there is none or it is empty: the command is the whole line,
/// run through the shell as written.
#[must_use]
pub fn acceptance_command(verify_md: &str) -> Option<String> {
    for line in verify_md.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("command")
            && let Some(value) = rest.trim_start().strip_prefix(':')
        {
            let value = value.trim();
            return (!value.is_empty()).then(|| value.to_owned());
        }
    }
    None
}

/// The first line of `text` whose value for `key` is non-empty: the `key` at the start, or
/// after a list dash. The value is trimmed but may keep trailing markers.
#[must_use]
pub(crate) fn field_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim_start();
        let line = match line.strip_prefix('-') {
            Some(rest) if rest.starts_with([' ', '\t']) => rest.trim_start(),
            _ => line,
        };
        line.strip_prefix(key).map(|value| value.trim().to_owned())
    })
}

/// The command of the first `kpi::` line of a `loop.md` body: everything up to the next
/// `direction::`, `blind::` or `value::` marker, with one pair of backticks removed.
#[must_use]
pub(crate) fn kpi_command(text: &str) -> Option<String> {
    let raw = field_value(text, "kpi::")?;
    let cut = ["direction::", "blind::", "value::"]
        .iter()
        .filter_map(|key| {
            raw.match_indices(key)
                .map(|(at, _)| at)
                .find(|at| *at == 0 || raw[..*at].ends_with([' ', '\t']))
        })
        .min()
        .unwrap_or(raw.len());
    let command = raw[..cut].trim();
    let command = if command.len() >= 2 && command.starts_with('`') && command.ends_with('`') {
        &command[1..command.len() - 1]
    } else {
        command
    };
    (!command.is_empty()).then(|| command.to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandAuthor {
    Me,
    Agent,
    Other(String),
}

#[must_use]
pub fn command_author(verify_md: &str) -> Option<CommandAuthor> {
    for line in verify_md.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("written-by")
            && let Some(value) = rest.trim_start().strip_prefix(':')
        {
            return Some(match value.trim() {
                "me" => CommandAuthor::Me,
                "agent" => CommandAuthor::Agent,
                other => CommandAuthor::Other(other.to_owned()),
            });
        }
    }
    None
}

#[must_use]
pub fn command_trusted(verify_md: &str) -> bool {
    verify_md.lines().any(|line| {
        let trimmed = line.trim_start();
        !trimmed.starts_with('#')
            && trimmed
                .strip_prefix("trusted")
                .and_then(|rest| rest.trim_start().strip_prefix(':'))
                .is_some_and(|value| value.trim() == "true")
    })
}

pub fn command_trust(verify_md: &str) -> Result<(), String> {
    match command_author(verify_md) {
        Some(CommandAuthor::Me) => Ok(()),
        Some(CommandAuthor::Agent) if command_trusted(verify_md) => Ok(()),
        Some(CommandAuthor::Agent) => Err("its command says 'written-by: agent'".to_owned()),
        Some(CommandAuthor::Other(value)) => {
            Err(format!("its 'written-by: {value}' is not 'me' or 'agent'"))
        }
        None => Err("it has no 'written-by:' line".to_owned()),
    }
}

/// Where the acceptance command runs: the `repo:` the project declares, else
/// the project folder.
#[must_use]
pub fn run_dir(project_dir: &Path, doc: &Document) -> PathBuf {
    let base = std::fs::canonicalize(project_dir).unwrap_or_else(|_| project_dir.to_path_buf());
    match frontmatter_value(doc, "repo").filter(|repo| !repo.is_empty()) {
        None => base,
        Some(repo) if Path::new(repo).is_absolute() => PathBuf::from(repo),
        Some(repo) => base.join(repo),
    }
}
