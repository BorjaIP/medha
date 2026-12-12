//! Single-pass, zero-regex line scanner that builds the `SpanTable`.
//!
//! Parsing is lossless: malformed ledgers still produce a table, and the
//! strict contract checks live in [`validate_project`].

use std::collections::HashMap;
use std::ops::Range;

use crate::ledger::line_index::{LineIndex, LineMeta, Span};
use crate::ledger::model::{
    ArchivedLogSection, DocumentKind, LogEntry, OrphanedBlock, SectionBlock, SectionKind, SpanTable,
};

mod events;
mod frontmatter;
mod lines;
mod sections;
mod tasks;
mod validate;

use events::parse_event;
use frontmatter::parse_frontmatter;
use lines::{conflict_marker_lines, fence_closes, fence_open, is_blank, is_indented};
use sections::classify_section;
use tasks::{TaskBuilder, parse_field_header};

pub use validate::validate_project;

const EVENT_SEP: &str = " · ";

/// Parse an indexed document into its kind and span table.
pub(crate) fn parse(raw: &str, index: &LineIndex) -> (DocumentKind, SpanTable) {
    let lines = index.lines.as_slice();
    let frontmatter = parse_frontmatter(raw, lines);
    let kind = if frontmatter.is_none()
        && lines
            .first()
            .is_some_and(|l| l.content.slice(raw).starts_with("# Log "))
    {
        DocumentKind::MonthlyLog
    } else {
        DocumentKind::Project
    };
    let body_start = frontmatter.as_ref().map_or(0, |f| match f.close_line {
        Some(close) => close + 1,
        None => lines.len(),
    });

    let mut scan = Scan {
        raw,
        lines,
        kind,
        spans: SpanTable {
            frontmatter,
            sections: Vec::new(),
            tasks: Vec::new(),
            log_entries: Vec::new(),
            fenced_lines: Vec::new(),
            unterminated_fence: None,
            orphaned_blocks: Vec::new(),
            conflict_marker_lines: conflict_marker_lines(raw, lines),
        },
        task: None,
        fence: None,
        archived_entry: None,
    };
    scan.run(body_start);
    (kind, scan.spans)
}

struct Fence {
    byte: u8,
    len: usize,
    open_line: usize,
}

struct Scan<'a> {
    raw: &'a str,
    lines: &'a [LineMeta],
    kind: DocumentKind,
    spans: SpanTable,
    task: Option<TaskBuilder>,
    fence: Option<Fence>,
    /// Index into `spans.log_entries` while inside an archived section.
    archived_entry: Option<usize>,
}

impl Scan<'_> {
    fn run(&mut self, body_start: usize) {
        let lines = self.lines;
        let raw = self.raw;
        for (i, line) in lines.iter().enumerate().skip(body_start) {
            let content = line.content.slice(raw);

            if let Some(open) = &self.fence {
                if fence_closes(content, open.byte, open.len) {
                    let start = open.open_line;
                    self.spans.fenced_lines.push(start..i + 1);
                    self.fence = None;
                }
                continue;
            }
            if let Some((byte, len)) = fence_open(content) {
                self.finish_task();
                self.fence = Some(Fence {
                    byte,
                    len,
                    open_line: i,
                });
                continue;
            }
            if let Some(heading) = content.strip_prefix("## ") {
                self.finish_task();
                self.open_section(i, heading.trim());
                continue;
            }
            if let Some(builder) = self.parse_task_header(i) {
                self.finish_task();
                self.task = Some(builder);
                continue;
            }
            if self.task.is_some() {
                if is_blank(content) || is_indented(content) {
                    self.task_line(i, content);
                    continue;
                }
                self.finish_task();
            }
            if is_blank(content) {
                continue;
            }
            if is_indented(content) {
                if let Some((_, name, _)) = parse_field_header(content) {
                    self.spans.orphaned_blocks.push(OrphanedBlock {
                        line_no: line.line_no,
                        raw_name: name.to_string(),
                        span: line.content,
                    });
                }
                continue;
            }
            if self.kind == DocumentKind::MonthlyLog
                && let Some(event) = parse_event(i, line, content)
            {
                self.spans.log_entries.push(LogEntry::Event(event));
            }
        }

        let n = lines.len();
        self.finish_task();
        if let Some(open) = self.fence.take() {
            self.spans.unterminated_fence = Some(open.open_line + 1);
            self.spans.fenced_lines.push(open.open_line..n);
        }
        self.close_sections();
    }

    fn open_section(&mut self, line: usize, heading: &str) {
        let kind = classify_section(heading);
        self.archived_entry = None;
        if let SectionKind::ArchivedTask { timestamp, slug } = &kind {
            self.archived_entry = Some(self.spans.log_entries.len());
            self.spans
                .log_entries
                .push(LogEntry::Archived(ArchivedLogSection {
                    heading_line: line,
                    line_range: line..line + 1,
                    span: self.lines[line].full,
                    timestamp: timestamp.clone(),
                    slug: slug.clone(),
                    task: None,
                }));
        }
        self.spans.sections.push(SectionBlock {
            heading: heading.to_string(),
            heading_line: line,
            line_range: line..line + 1,
            span: self.lines[line].full,
            kind,
        });
    }

    /// Fill each section's end from the next heading (or EOF), then mirror it
    /// onto the archived log entries.
    fn close_sections(&mut self) {
        let n = self.lines.len();
        let ends: Vec<usize> = self
            .spans
            .sections
            .iter()
            .skip(1)
            .map(|s| s.heading_line)
            .chain(std::iter::once(n))
            .collect();
        let mut by_heading: HashMap<usize, (Range<usize>, Span)> = HashMap::new();
        for (section, end) in self.spans.sections.iter_mut().zip(ends) {
            section.line_range = section.heading_line..end;
            section.span = Span::new(
                self.lines[section.heading_line].full.start,
                self.lines[end - 1].full.end,
            );
            by_heading.insert(
                section.heading_line,
                (section.line_range.clone(), section.span),
            );
        }
        for entry in &mut self.spans.log_entries {
            if let LogEntry::Archived(archived) = entry
                && let Some((range, span)) = by_heading.get(&archived.heading_line)
            {
                archived.line_range = range.clone();
                archived.span = *span;
            }
        }
    }
}
