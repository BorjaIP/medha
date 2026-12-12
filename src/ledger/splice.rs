//! The byte-splice writer: every mutation is a set of non-overlapping splices
//! against the raw text, applied in one left-to-right pass. Nothing is ever
//! serialized back from the tree, so untouched bytes survive verbatim.

use crate::ledger::document::Document;
use crate::ledger::error::CodecError;
use crate::ledger::line_index::{LineEol, Span};
use crate::ledger::model::BlockKind;

mod blocks;
mod fields;
mod log;
mod tasks;

pub(super) const STATUSES: [&str; 5] = ["backlog", "in-progress", "review", "done", "blocked"];

/// Replace `span` of the raw text with `replacement`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Splice {
    pub span: Span,
    pub replacement: String,
}

/// Apply non-overlapping splices to `raw` in one pass.
///
/// # Errors
/// [`CodecError::OverlappingSplice`] when a span is out of range, off a
/// character boundary, identical to another, or overlaps its predecessor.
pub fn apply_splices(raw: &str, mut splices: Vec<Splice>) -> Result<String, CodecError> {
    for s in &splices {
        let Span { start, end } = s.span;
        if start > end
            || end > raw.len()
            || !raw.is_char_boundary(start)
            || !raw.is_char_boundary(end)
        {
            return Err(CodecError::OverlappingSplice {
                first: s.span,
                second: s.span,
            });
        }
    }
    splices.sort_by_key(|s| (s.span.start, s.span.end));
    for pair in splices.windows(2) {
        let (prev, curr) = (&pair[0].span, &pair[1].span);
        if prev.end > curr.start || prev == curr {
            return Err(CodecError::OverlappingSplice {
                first: *prev,
                second: *curr,
            });
        }
    }

    let capacity = raw.len() + splices.iter().map(|s| s.replacement.len()).sum::<usize>();
    let mut out = String::with_capacity(capacity);
    let mut cursor = 0;
    for s in &splices {
        out.push_str(&raw[cursor..s.span.start]);
        out.push_str(&s.replacement);
        cursor = s.span.end;
    }
    out.push_str(&raw[cursor..]);
    Ok(out)
}

pub(super) fn invalid(key: &str, reason: &str) -> CodecError {
    CodecError::InvalidFieldValue {
        key: key.to_string(),
        reason: reason.to_string(),
    }
}

/// Keys are `[a-z0-9_-]+`.
pub(super) fn check_key(key: &str) -> Result<(), CodecError> {
    let ok = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(invalid(key, "key must be non-empty and match [a-z0-9_-]"))
    }
}

/// An inline `key::value` value: non-empty, no whitespace, no NUL.
pub(super) fn check_token(key: &str, value: &str) -> Result<(), CodecError> {
    if value.is_empty() || value.bytes().any(|b| b.is_ascii_whitespace() || b == 0) {
        return Err(invalid(
            key,
            "value must be non-empty and contain no whitespace or NUL",
        ));
    }
    Ok(())
}

/// A single line of text: no CR, LF or NUL.
pub(super) fn check_line(key: &str, value: &str) -> Result<(), CodecError> {
    if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return Err(invalid(key, "value must be a single line without NUL"));
    }
    Ok(())
}

/// An unknown block name is written between `**` and `:**`, so it must survive a re-parse.
pub(super) fn check_block_kind(kind: &BlockKind) -> Result<(), CodecError> {
    match kind {
        BlockKind::Unknown(name)
            if name.is_empty()
                || name
                    .bytes()
                    .any(|b| matches!(b, b'*' | b':' | b'\r' | b'\n' | 0)) =>
        {
            Err(invalid(
                name,
                "block name must be non-empty without *, :, CR, LF or NUL",
            ))
        }
        _ => Ok(()),
    }
}

pub(super) fn is_kebab(slug: &str) -> bool {
    !slug.is_empty()
        && slug.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

pub(super) fn block_line(indent: &str, kind: &BlockKind, value: &str) -> String {
    if value.is_empty() {
        format!("{indent}**{}:**", kind.canonical_name())
    } else {
        format!("{indent}**{}:** {value}", kind.canonical_name())
    }
}

impl Document {
    pub(super) fn commit(&mut self, splices: Vec<Splice>) -> Result<(), CodecError> {
        let next = apply_splices(&self.raw, splices)?;
        self.reindex(next);
        Ok(())
    }

    pub(super) fn line_is_blank(&self, idx: usize) -> bool {
        self.lines.lines.get(idx).is_some_and(|l| {
            l.content
                .slice(&self.raw)
                .bytes()
                .all(|b| b == b' ' || b == b'\t')
        })
    }

    /// The splice that adds `new_line` as a new line after line `line_idx`,
    /// using the file's dominant EOL and never adding a final newline the file
    /// did not have.
    #[must_use]
    pub fn insert_line_after(&self, line_idx: usize, new_line: &str) -> Splice {
        let eol = self.lines.dominant_eol.as_str();
        match self.lines.lines.get(line_idx) {
            Some(anchor) if anchor.eol != LineEol::None => Splice {
                span: Span::new(anchor.full.end, anchor.full.end),
                replacement: format!("{new_line}{eol}"),
            },
            Some(anchor) => Splice {
                span: Span::new(anchor.full.end, anchor.full.end),
                replacement: format!("{eol}{new_line}"),
            },
            None => Splice {
                span: Span::new(self.raw.len(), self.raw.len()),
                replacement: format!("{eol}{new_line}"),
            },
        }
    }
}
