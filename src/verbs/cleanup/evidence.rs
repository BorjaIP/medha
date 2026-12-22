use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::verbs::git_output;

fn names<'a>(trace: &str, ignored: &[&'a str], root: &Path) -> Vec<&'a str> {
    let path_char = |c: char| c.is_alphanumeric() || "_-./\\".contains(c);
    let prefix = format!("{}/", root.display());
    let mut matches = std::collections::BTreeMap::new();
    for &file in ignored {
        for (at, _) in trace.match_indices(file) {
            let end = at + file.len();
            let before = &trace[..at];
            let after = &trace[end..];
            let before = before
                .strip_suffix(&prefix)
                .or_else(|| before.strip_suffix("./"))
                .unwrap_or(before);
            if before.ends_with(path_char) {
                continue;
            }
            if !after.trim_start_matches('.').starts_with(path_char) {
                let found = matches.entry(end).or_insert(file);
                if file.len() > found.len() {
                    *found = file;
                }
            }
        }
    }
    matches.into_values().collect()
}

fn preserved(root: &Path, relative: &str, others: &[PathBuf]) -> bool {
    let Ok(source) = root.join(relative).canonicalize() else {
        return false;
    };
    if !source.starts_with(root) || !source.is_file() {
        return false;
    }
    let Ok(bytes) = fs::read(source) else {
        return false;
    };
    others.iter().any(|other| {
        let Ok(copy) = other.join(relative).canonicalize() else {
            return false;
        };
        copy.starts_with(other)
            && !copy.starts_with(root)
            && copy.is_file()
            && fs::read(copy).is_ok_and(|content| content == bytes)
    })
}

pub(super) fn protect(
    path: &Path,
    traces: &[&str],
    candidates: &HashSet<PathBuf>,
) -> Result<(), String> {
    if traces.is_empty() {
        return Ok(());
    }
    let ignored = git_output(
        path,
        &[
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
        ],
    )
    .ok_or("cannot list ignored files")?;
    let ignored: Vec<_> = ignored.split_terminator('\0').collect();
    let mut files = traces
        .iter()
        .flat_map(|trace| names(trace, &ignored, path))
        .peekable();
    if files.peek().is_none() {
        return Ok(());
    }
    let root = path.canonicalize().map_err(|e| e.to_string())?;
    let list = git_output(path, &["worktree", "list", "--porcelain", "-z"])
        .ok_or("cannot list worktrees")?;
    let others: Vec<_> = list
        .split('\0')
        .filter_map(|line| line.strip_prefix("worktree "))
        .enumerate()
        .filter_map(|(index, path)| {
            let other = fs::canonicalize(path).ok()?;
            let main_checkout = index == 0;
            (main_checkout || !candidates.contains(&other)).then_some(other)
        })
        .collect();
    for file in files {
        if !preserved(&root, file, &others) {
            return Err(format!(
                "ignored trace document {file}: copy it out or commit it"
            ));
        }
    }
    Ok(())
}
