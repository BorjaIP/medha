//! Line, fence and timestamp predicates the scanner reads a document with.

use crate::ledger::line_index::LineMeta;

pub(super) fn is_blank(content: &str) -> bool {
    content.bytes().all(|b| b == b' ' || b == b'\t')
}

pub(super) fn is_indented(content: &str) -> bool {
    content.starts_with([' ', '\t'])
}

fn has_marker(content: &str, marker: &str) -> bool {
    content
        .strip_prefix(marker)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// Line numbers of git conflict markers anywhere in the file, frontmatter and
/// fences included. `=======` and `|||||||` count only inside an open conflict.
pub(super) fn conflict_marker_lines(raw: &str, lines: &[LineMeta]) -> Vec<usize> {
    let mut in_conflict = false;
    let mut found = Vec::new();
    for line in lines {
        let content = line.content.slice(raw);
        let marker = if has_marker(content, "<<<<<<<") {
            in_conflict = true;
            true
        } else if has_marker(content, ">>>>>>>") {
            in_conflict = false;
            true
        } else {
            in_conflict && (content == "=======" || content == "|||||||")
        };
        if marker {
            found.push(line.line_no);
        }
    }
    found
}

/// The fence byte and run length if the line opens a fence at column 0.
pub(super) fn fence_open(content: &str) -> Option<(u8, usize)> {
    let byte = *content.as_bytes().first()?;
    if byte != b'`' && byte != b'~' {
        return None;
    }
    let run = content.bytes().take_while(|&b| b == byte).count();
    if byte == b'`' && content[run..].contains('`') {
        return None;
    }
    (run >= 3).then_some((byte, run))
}

pub(super) fn fence_closes(content: &str, byte: u8, open_len: usize) -> bool {
    let run = content.bytes().take_while(|&b| b == byte).count();
    run >= open_len && is_blank(&content[run..])
}

pub(super) fn is_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 16
        && b.iter().enumerate().all(|(i, &c)| match i {
            4 | 7 => c == b'-',
            10 => c == b' ',
            13 => c == b':',
            _ => c.is_ascii_digit(),
        })
}
