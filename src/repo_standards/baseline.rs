//! The frozen offenders: `<path>\t<lines>\t<comments>`, one file per line.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use super::walk::{Counts, FileCounts};

/// Read the baseline, empty when the file does not exist yet.
pub fn read(path: &Path) -> io::Result<BTreeMap<String, Counts>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error),
    };
    let mut frozen = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let mut parsed = None;
        if let [rel, lines, comments] = fields.as_slice()
            && let (Ok(lines), Ok(comments)) = (lines.parse::<usize>(), comments.parse::<usize>())
        {
            parsed = Some((*rel, lines, comments));
        }
        let Some((rel, lines, comments)) = parsed else {
            return Err(malformed(index, line));
        };
        frozen.insert(rel.to_owned(), Counts { lines, comments });
    }
    Ok(frozen)
}

/// Write every file that is over the cap or carries a comment, and count them.
pub fn write(path: &Path, files: &[FileCounts], max_lines: usize) -> io::Result<usize> {
    let rows: Vec<String> = files
        .iter()
        .filter(|file| file.counts.lines > max_lines || file.counts.comments > 0)
        .map(|file| {
            format!(
                "{}\t{}\t{}",
                file.path, file.counts.lines, file.counts.comments
            )
        })
        .collect();
    let mut body = rows.join("\n");
    if !rows.is_empty() {
        body.push('\n');
    }
    fs::write(path, body)?;
    Ok(rows.len())
}

fn malformed(index: usize, line: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "baseline line {} is not <path>\\t<lines>\\t<comments>: {line}",
            index + 1
        ),
    )
}
