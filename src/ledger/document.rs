//! `Document`: the raw bytes plus the line index and span table over them.

use std::path::Path;

use crate::ledger::error::CodecError;
use crate::ledger::line_index::LineIndex;
use crate::ledger::model::{
    DocumentKind, FrontmatterBlock, LogEntry, SectionBlock, SpanTable, TaskBlock,
};
use crate::ledger::parser;

/// A ledger file, losslessly held. Mutations (see `splice.rs`) edit `raw` by
/// byte splices and re-index, so spans never go stale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub(crate) raw: String,
    pub(crate) lines: LineIndex,
    pub(crate) spans: SpanTable,
    pub(crate) kind: DocumentKind,
}

impl Document {
    /// Parse bytes that must be UTF-8 and free of NUL.
    ///
    /// # Errors
    /// [`CodecError::InvalidUtf8`] or [`CodecError::NulByte`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CodecError> {
        let text = std::str::from_utf8(bytes).map_err(|e| CodecError::InvalidUtf8 {
            byte_offset: e.valid_up_to(),
        })?;
        Self::parse(text)
    }

    /// Parse text that must be free of NUL. Malformed ledgers still parse;
    /// see [`Document::validate_project`].
    ///
    /// # Errors
    /// [`CodecError::NulByte`].
    pub fn parse(raw: impl Into<String>) -> Result<Self, CodecError> {
        let raw = raw.into();
        if let Some(byte_offset) = raw.bytes().position(|b| b == 0) {
            return Err(CodecError::NulByte { byte_offset });
        }
        let (lines, spans, kind) = Self::analyze(&raw);
        Ok(Self {
            raw,
            lines,
            spans,
            kind,
        })
    }

    /// Read and parse a file.
    ///
    /// # Errors
    /// [`CodecError::Io`] if the file cannot be read, plus the `from_bytes` errors.
    pub fn read_file(path: &Path) -> Result<Self, CodecError> {
        let bytes = std::fs::read(path).map_err(|e| CodecError::Io {
            path: path.to_path_buf(),
            message: e.to_string(),
        })?;
        Self::from_bytes(&bytes)
    }

    fn analyze(raw: &str) -> (LineIndex, SpanTable, DocumentKind) {
        let lines = LineIndex::build(raw);
        let (kind, spans) = parser::parse(raw, &lines);
        (lines, spans, kind)
    }

    /// Swap in new raw text and rebuild the index over it.
    pub(crate) fn reindex(&mut self, raw: String) {
        let (lines, spans, kind) = Self::analyze(&raw);
        self.raw = raw;
        self.lines = lines;
        self.spans = spans;
        self.kind = kind;
    }

    /// The strict contract checks for a `project.md`.
    ///
    /// # Errors
    /// The first [`CodecError`] found; see [`parser::validate_project`].
    pub fn validate_project(&self) -> Result<(), CodecError> {
        parser::validate_project(self)
    }

    #[must_use]
    pub fn kind(&self) -> DocumentKind {
        self.kind
    }

    #[must_use]
    pub fn line_index(&self) -> &LineIndex {
        &self.lines
    }

    #[must_use]
    pub fn frontmatter(&self) -> Option<&FrontmatterBlock> {
        self.spans.frontmatter.as_ref()
    }

    #[must_use]
    pub fn sections(&self) -> &[SectionBlock] {
        &self.spans.sections
    }

    #[must_use]
    pub fn tasks(&self) -> &[TaskBlock] {
        &self.spans.tasks
    }

    #[must_use]
    pub fn log_entries(&self) -> &[LogEntry] {
        &self.spans.log_entries
    }

    #[must_use]
    pub fn span_table(&self) -> &SpanTable {
        &self.spans
    }

    /// The task with this slug.
    ///
    /// # Errors
    /// [`CodecError::DuplicateSlug`] if two tasks carry it.
    pub fn find_task(&self, slug: &str) -> Result<Option<&TaskBlock>, CodecError> {
        let mut matches = self.spans.tasks.iter().filter(|t| t.slug() == Some(slug));
        let first = matches.next();
        if let (Some(first), Some(second)) = (first, matches.next()) {
            return Err(CodecError::DuplicateSlug {
                slug: slug.to_string(),
                first_line: first.header_line + 1,
                second_line: second.header_line + 1,
            });
        }
        Ok(first)
    }

    /// Like [`Document::find_task`], but a missing task is an error.
    ///
    /// # Errors
    /// [`CodecError::TaskNotFound`] and the `find_task` errors.
    pub fn require_task(&self, slug: &str) -> Result<&TaskBlock, CodecError> {
        self.find_task(slug)?
            .ok_or_else(|| CodecError::TaskNotFound {
                slug: slug.to_string(),
            })
    }

    /// The document text, byte for byte.
    #[must_use]
    pub fn render(&self) -> &str {
        &self.raw
    }

    #[must_use]
    pub fn render_bytes(&self) -> &[u8] {
        self.raw.as_bytes()
    }
}
