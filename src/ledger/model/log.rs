use std::ops::Range;

use crate::ledger::line_index::Span;

use super::TaskBlock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEventLine {
    pub line: usize,
    pub span: Span,
    pub timestamp: String,
    pub event: String,
    pub slug: String,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedLogSection {
    pub heading_line: usize,
    pub line_range: Range<usize>,
    pub span: Span,
    pub timestamp: String,
    pub slug: String,
    pub task: Option<TaskBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEntry {
    Event(LogEventLine),
    Archived(ArchivedLogSection),
}
