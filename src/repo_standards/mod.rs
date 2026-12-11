//! The repository's own size-and-comment ratchet: `cargo xtask check-repo`.
//!
//! A code file may not pass [`MAX_LINES`], and a file that carried no comments may not
//! gain one. Everything already over either line is frozen in `tests/repo-standards-baseline.tsv`
//! at the size it had, so the check can only ratchet down: a frozen file that grows fails,
//! a new offender fails, and a frozen line whose file shrank fails until it is dropped.

mod baseline;
mod comments;
mod walk;

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

pub use comments::{Language, comment_lines, strip_strings};
pub use walk::{Counts, FileCounts, scan};

/// The line cap for one code file.
pub const MAX_LINES: usize = 300;

/// Where the frozen offenders live, relative to the repository root.
pub fn baseline_path(root: &Path) -> PathBuf {
    root.join("tests").join("repo-standards-baseline.tsv")
}

/// What one run found, in the order a reader should see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub scanned: usize,
    pub frozen: usize,
    pub worst: Option<(String, usize)>,
    pub problems: Vec<String>,
}

impl Report {
    /// One line for a successful run.
    pub fn summary(&self) -> String {
        let mut line = format!(
            "{} files within the ratchet ({} frozen)",
            self.scanned, self.frozen
        );
        if let Some((path, lines)) = &self.worst {
            line.push_str(&format!(", worst {path} at {lines} lines"));
        }
        line
    }
}

/// Compare the tree against its baseline.
///
/// # Errors
/// The baseline exists and cannot be read, or a line of it is not
/// `<path>\\t<lines>\\t<comments>`.
pub fn check(root: &Path, max_lines: usize) -> io::Result<Report> {
    let files = scan(root);
    let frozen = baseline::read(&baseline_path(root))?;
    let mut problems = Vec::new();
    for file in &files {
        problems.extend(compare(file, frozen.get(&file.path), max_lines));
    }
    let live: BTreeSet<&str> = files.iter().map(|file| file.path.as_str()).collect();
    for path in frozen.keys() {
        if !live.contains(path.as_str()) {
            problems.push(format!(
                "{path}: the baseline names a file that is gone or fits; drop the line"
            ));
        }
    }
    Ok(Report {
        scanned: files.len(),
        frozen: frozen.len(),
        worst: files
            .iter()
            .max_by_key(|file| file.counts.lines)
            .map(|file| (file.path.clone(), file.counts.lines)),
        problems,
    })
}

/// Rewrite the baseline from the tree as it is, returning how many entries it holds.
///
/// # Errors
/// The baseline cannot be written.
pub fn freeze(root: &Path, max_lines: usize) -> io::Result<usize> {
    let files = scan(root);
    baseline::write(&baseline_path(root), &files, max_lines)
}

fn compare(file: &FileCounts, frozen: Option<&Counts>, max_lines: usize) -> Vec<String> {
    let mut problems = Vec::new();
    match frozen {
        None => {
            if file.counts.lines > max_lines {
                problems.push(format!(
                    "{}: {} lines, over the {max_lines}-line cap",
                    file.path, file.counts.lines
                ));
            }
            if file.counts.comments > 0 {
                problems.push(format!(
                    "{}: {} comment line(s) in a file that carried none",
                    file.path, file.counts.comments
                ));
            }
        }
        Some(was) => {
            if file.counts.lines > was.lines {
                problems.push(format!(
                    "{}: grew from {} to {} lines",
                    file.path, was.lines, file.counts.lines
                ));
            }
            if file.counts.comments > was.comments {
                problems.push(format!(
                    "{}: {} comment line(s), the baseline recorded {}",
                    file.path, file.counts.comments, was.comments
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, lines: usize, comments: usize) -> FileCounts {
        FileCounts {
            path: path.to_owned(),
            counts: Counts { lines, comments },
        }
    }

    #[test]
    fn a_new_file_may_not_arrive_over_the_cap_or_carrying_a_comment() {
        let long = compare(&file("src/big.rs", 301, 0), None, MAX_LINES);
        assert_eq!(long.len(), 1);
        let noisy = compare(&file("src/new.rs", 10, 1), None, MAX_LINES);
        assert_eq!(noisy.len(), 1);
        assert!(noisy[0].contains("carried none"));
        assert!(compare(&file("src/ok.rs", 300, 0), None, MAX_LINES).is_empty());
    }

    #[test]
    fn a_frozen_file_may_shrink_but_not_grow() {
        let was = Counts {
            lines: 400,
            comments: 2,
        };
        assert!(compare(&file("src/old.rs", 400, 2), Some(&was), MAX_LINES).is_empty());
        assert!(compare(&file("src/old.rs", 380, 0), Some(&was), MAX_LINES).is_empty());
        assert_eq!(
            compare(&file("src/old.rs", 401, 2), Some(&was), MAX_LINES).len(),
            1
        );
        assert_eq!(
            compare(&file("src/old.rs", 400, 3), Some(&was), MAX_LINES).len(),
            1
        );
    }
}
