//! `CodecError` and its mapping onto the authoritative exit-code table.

use std::path::PathBuf;

use thiserror::Error;

use crate::error::MedhaError;
use crate::exit;
use crate::ledger::line_index::Span;

/// Everything the ledger codec can refuse. Lines are 1-based.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CodecError {
    #[error("task not found: {slug}")]
    TaskNotFound { slug: String },
    #[error(
        "splice out of range, off a character boundary or overlapping: {first:?} and {second:?}"
    )]
    OverlappingSplice { first: Span, second: Span },
    #[error("cannot read {}: {message}", .path.display())]
    Io { path: PathBuf, message: String },
    #[error("invalid UTF-8 at byte {byte_offset}")]
    InvalidUtf8 { byte_offset: usize },
    #[error("NUL byte at byte {byte_offset}")]
    NulByte { byte_offset: usize },
    #[error("invalid value for {key}: {reason}")]
    InvalidFieldValue { key: String, reason: String },
    #[error("duplicate slug {slug}: lines {first_line} and {second_line}")]
    DuplicateSlug {
        slug: String,
        first_line: usize,
        second_line: usize,
    },
    #[error("line {line}: task {slug} has no status:: field")]
    MissingStatus { slug: String, line: usize },
    #[error("line {line}: task {slug} repeats {key}::")]
    DuplicateInlineField {
        slug: String,
        key: String,
        line: usize,
    },
    #[error("line {open_line}: frontmatter is never closed")]
    UnterminatedFrontmatter { open_line: usize },
    #[error("line {open_line}: code fence is never closed")]
    UnterminatedFence { open_line: usize },
    #[error("line {line}: {detail}")]
    UnterminatedBlock { line: usize, detail: String },
    #[error("line {line}: unresolved merge conflict marker")]
    ConflictMarker { line: usize },
    #[error("already archived: {slug}")]
    AlreadyArchived { slug: String },
}

impl CodecError {
    /// The process exit code from the table in `docs/guardrails.md`.
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        match self {
            CodecError::TaskNotFound { .. } | CodecError::OverlappingSplice { .. } => exit::FAILURE,
            CodecError::Io { .. }
            | CodecError::InvalidUtf8 { .. }
            | CodecError::NulByte { .. }
            | CodecError::InvalidFieldValue { .. } => exit::USAGE,
            CodecError::DuplicateSlug { .. }
            | CodecError::MissingStatus { .. }
            | CodecError::DuplicateInlineField { .. }
            | CodecError::UnterminatedFrontmatter { .. }
            | CodecError::UnterminatedFence { .. }
            | CodecError::UnterminatedBlock { .. }
            | CodecError::ConflictMarker { .. }
            | CodecError::AlreadyArchived { .. } => exit::CONTRACT,
        }
    }
}

impl From<CodecError> for MedhaError {
    fn from(err: CodecError) -> Self {
        let message = err.to_string();
        match err.exit_code() {
            exit::USAGE => MedhaError::Usage(message),
            exit::CONTRACT => MedhaError::Contract(message),
            _ => MedhaError::Failure(message),
        }
    }
}
