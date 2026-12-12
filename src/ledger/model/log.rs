//! Log nodes of the span table: event lines and archived sections.

use std::ops::Range;

use crate::ledger::line_index::Span;

use super::TaskBlock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEventLine {
    /// 0-based.
    pub line: usize,
    /// The line's content (EOL excluded).
    pub span: Span,
    /// `YYYY-MM-DD HH:MM`, or the date of an `override-wip` line.
    pub timestamp: String,
    /// `created`, `done`, `override-wip`, ...
    pub event: String,
    /// Kebab-case slug or `-`.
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
    /// The first task directly under the heading, if any.
    pub task: Option<TaskBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEntry {
    Event(LogEventLine),
    Archived(ArchivedLogSection),
}
