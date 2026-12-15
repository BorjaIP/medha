use std::path::Path;

use crate::ledger::error::CodecError;
use crate::ledger::line_index::LineIndex;
use crate::ledger::model::{
    DocumentKind, FrontmatterBlock, LogEntry, SectionBlock, SpanTable, TaskBlock,
};
use crate::ledger::parser;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub(crate) raw: String,
    pub(crate) lines: LineIndex,
    pub(crate) spans: SpanTable,
    pub(crate) kind: DocumentKind,
}

impl Document {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CodecError> {
        let text = std::str::from_utf8(bytes).map_err(|e| CodecError::InvalidUtf8 {
            byte_offset: e.valid_up_to(),
        })?;
        Self::parse(text)
    }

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

    pub(crate) fn reindex(&mut self, raw: String) {
        let (lines, spans, kind) = Self::analyze(&raw);
        self.raw = raw;
        self.lines = lines;
        self.spans = spans;
        self.kind = kind;
    }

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

    pub fn require_task(&self, slug: &str) -> Result<&TaskBlock, CodecError> {
        self.find_task(slug)?
            .ok_or_else(|| CodecError::TaskNotFound {
                slug: slug.to_string(),
            })
    }

    #[must_use]
    pub fn render(&self) -> &str {
        &self.raw
    }

    #[must_use]
    pub fn render_bytes(&self) -> &[u8] {
        self.raw.as_bytes()
    }
}
