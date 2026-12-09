//! The ledger codec: a span-preserving Markdown CST for `project.md` and
//! `logs/YYYY-MM.md`, and a byte-splice writer that never re-serializes.
//!
//! Every verb reads and mutates ledger documents through this module alone.

pub mod document;
pub mod error;
pub mod line_index;
pub mod model;
pub mod parser;
pub mod splice;

pub use document::Document;
pub use error::CodecError;
pub use line_index::{Eol, LineEol, LineIndex, LineMeta, Span};
pub use model::{
    ArchivedLogSection, BlockKind, CheckboxState, DocumentKind, FieldBlock, FrontmatterBlock,
    FrontmatterField, InlineField, LogEntry, LogEventLine, NewTask, OrphanedBlock, SectionBlock,
    SectionKind, SpanTable, TaskBlock,
};
pub use parser::validate_project;
pub use splice::{Splice, apply_splices};
