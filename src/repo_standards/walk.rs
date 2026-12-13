//! Every code file under the root, with what the ratchet measures about it.

use std::fs;
use std::path::Path;

use crate::plugin_bundle;

use super::comments::{Language, comment_lines};

const SKIPPED: [&str; 8] = [
    ".git",
    "target",
    "node_modules",
    "__pycache__",
    "dist",
    "fixtures",
    "assets",
    "examples",
];

/// Lines and comment lines in one file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Counts {
    pub lines: usize,
    pub comments: usize,
}

/// One file the ratchet reads, named relative to the root with `/` separators.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FileCounts {
    pub path: String,
    pub counts: Counts,
}

/// Every code file under `root`, ordered by path.
pub fn scan(root: &Path) -> Vec<FileCounts> {
    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort();
    files
}

fn collect(root: &Path, dir: &Path, files: &mut Vec<FileCounts>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !SKIPPED.contains(&entry.file_name().to_string_lossy().as_ref()) {
                collect(root, &path, files);
            }
            continue;
        }
        let Some(language) = Language::of(&path) else {
            continue;
        };
        let name = relative(root, &path);
        if generated(&name) {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        files.push(FileCounts {
            path: name,
            counts: Counts {
                lines: text.lines().count(),
                comments: comment_lines(&text, language).len(),
            },
        });
    }
}

/// Whether the repository generates this path, so the cap and the comment ban skip it.
pub fn generated(path: &str) -> bool {
    path == plugin_bundle::OUTPUT
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generated_bundle_is_out_of_scope_and_its_pieces_are_not() {
        assert!(generated(plugin_bundle::OUTPUT));
        assert!(generated("plugin/main.js"));
        assert!(!generated("plugin/src/00-plugin.js"));
        assert!(!generated("plugin/main.json"));
    }

    #[test]
    fn a_path_is_named_relative_to_the_root_with_slashes() {
        let root = Path::new("/repo");
        assert_eq!(
            relative(root, Path::new("/repo/src/verbs/queue.rs")),
            "src/verbs/queue.rs"
        );
    }
}
