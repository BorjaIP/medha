use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::verbs::git_output;

fn names<'a>(trace: &str, ignored: &[&'a str], prefixes: &[String]) -> Vec<&'a str> {
    let path_char = |c: char| c.is_alphanumeric() || "_-./\\".contains(c);
    let mut matches = std::collections::BTreeMap::new();
    for &file in ignored {
        for (at, _) in trace.match_indices(file) {
            let end = at + file.len();
            let before = &trace[..at];
            let after = &trace[end..];
            let before = prefixes
                .iter()
                .filter_map(|prefix| before.strip_suffix(prefix.as_str()))
                .min_by_key(|rest| rest.len())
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
    let root = path.canonicalize().map_err(|e| e.to_string())?;
    let prefixes = [
        format!("{}/", path.display()),
        format!("{}/", root.display()),
    ];
    let mut files = traces
        .iter()
        .flat_map(|trace| names(trace, &ignored, &prefixes))
        .peekable();
    if files.peek().is_none() {
        return Ok(());
    }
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

#[cfg(test)]
mod tests {
    use super::names;

    #[test]
    fn a_canonical_prefix_names_the_same_root() {
        let prefixes = ["/tmp/link/".to_owned(), "/private/tmp/link/".to_owned()];
        let trace = "ended · /private/tmp/link/docs/tasks/one.md";
        assert_eq!(
            names(trace, &["docs/tasks/one.md"], &prefixes),
            vec!["docs/tasks/one.md"]
        );
        let other = "ended · /tmp/other/docs/tasks/one.md";
        assert!(names(other, &["docs/tasks/one.md"], &prefixes).is_empty());
    }
}
