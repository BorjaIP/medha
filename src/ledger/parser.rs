//! Single-pass, zero-regex line scanner that builds the `SpanTable`.
//!
//! Parsing is lossless: malformed ledgers still produce a table, and the
//! strict contract checks live in [`validate_project`].

use std::collections::HashMap;
use std::ops::Range;

use crate::ledger::document::Document;
use crate::ledger::error::CodecError;
use crate::ledger::line_index::{LineIndex, LineMeta, Span};
use crate::ledger::model::{
    ArchivedLogSection, BlockKind, CheckboxState, DocumentKind, FieldBlock, FrontmatterBlock,
    FrontmatterField, InlineField, LogEntry, LogEventLine, OrphanedBlock, SectionBlock,
    SectionKind, SpanTable, TaskBlock,
};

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

// ---------------------------------------------------------------- frontmatter

fn parse_frontmatter(raw: &str, lines: &[LineMeta]) -> Option<FrontmatterBlock> {
    let first = lines.first()?;
    if first.content.slice(raw) != "---" {
        return None;
    }
    let close = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, l)| l.content.slice(raw).trim_end_matches([' ', '\t']) == "---")
        .map(|(i, _)| i);
    let end = close.unwrap_or(lines.len());

    let mut fields: Vec<FrontmatterField> = Vec::new();
    for (i, line) in lines.iter().enumerate().take(end).skip(1) {
        let content = line.content.slice(raw);
        let Some(&first_byte) = content.as_bytes().first() else {
            continue;
        };
        if first_byte == b' ' || first_byte == b'\t' {
            if let Some(field) = fields.last_mut()
                && field.line_range.end == i
            {
                field.line_range.end = i + 1;
            }
            continue;
        }
        if first_byte == b'#' {
            continue;
        }
        let Some(colon) = content.find(':') else {
            continue;
        };
        let key = content[..colon].trim_end();
        let start = line.content.start;
        fields.push(FrontmatterField {
            key: key.to_string(),
            key_span: Span::new(start, start + key.len()),
            value: clean_scalar(&content[colon + 1..]),
            raw_value_span: Span::new(start + colon + 1, line.content.end),
            line_range: i..i + 1,
        });
    }

    let span_start = first.full.start;
    let span_end = close.map_or(raw.len(), |c| lines[c].full.end);
    Some(FrontmatterBlock {
        open_line: 0,
        close_line: close,
        span: Span::new(span_start, span_end),
        fields,
    })
}

fn clean_scalar(value: &str) -> String {
    let mut v = value.trim_ascii();
    if let Some(quote) = v.chars().next().filter(|c| matches!(c, '"' | '\''))
        && let Some(close) = v[1..].find(quote)
        && let after = v[close + 2..].trim_ascii_start()
        && (after.is_empty() || after.starts_with('#'))
    {
        return v[1..=close].trim_ascii().to_string();
    }
    if let Some(pos) = [v.find(" #"), v.find("\t#")].into_iter().flatten().min() {
        v = v[..pos].trim_ascii_end();
    }
    let bytes = v.as_bytes();
    if bytes.len() >= 2 {
        let (a, z) = (bytes[0], bytes[bytes.len() - 1]);
        if a == z && (a == b'"' || a == b'\'') {
            v = v[1..v.len() - 1].trim_ascii();
        }
    }
    v.to_string()
}

// ------------------------------------------------------------- line predicates

fn is_blank(content: &str) -> bool {
    content.bytes().all(|b| b == b' ' || b == b'\t')
}

fn is_indented(content: &str) -> bool {
    content.starts_with([' ', '\t'])
}

fn has_marker(content: &str, marker: &str) -> bool {
    content
        .strip_prefix(marker)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// Line numbers of git conflict markers anywhere in the file, frontmatter and
/// fences included. `=======` and `|||||||` count only inside an open conflict.
fn conflict_marker_lines(raw: &str, lines: &[LineMeta]) -> Vec<usize> {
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
fn fence_open(content: &str) -> Option<(u8, usize)> {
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

fn fence_closes(content: &str, byte: u8, open_len: usize) -> bool {
    let run = content.bytes().take_while(|&b| b == byte).count();
    run >= open_len && is_blank(&content[run..])
}

fn is_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 16
        && b.iter().enumerate().all(|(i, &c)| match i {
            4 | 7 => c == b'-',
            10 => c == b' ',
            13 => c == b':',
            _ => c.is_ascii_digit(),
        })
}

fn classify_section(heading: &str) -> SectionKind {
    match heading {
        "Tasks" => SectionKind::Tasks,
        "Notes" => SectionKind::Notes,
        other => parse_archived_heading(other).unwrap_or(SectionKind::Other),
    }
}

fn parse_archived_heading(heading: &str) -> Option<SectionKind> {
    let mut parts = heading.split(EVENT_SEP);
    let timestamp = parts.next()?;
    let marker = parts.next()?;
    let slug = parts.next()?;
    if parts.next().is_some() || marker != "archived" || !is_timestamp(timestamp) || slug.is_empty()
    {
        return None;
    }
    Some(SectionKind::ArchivedTask {
        timestamp: timestamp.to_string(),
        slug: slug.to_string(),
    })
}

/// `(indent_len, name, offset_after_colon)` for an `  **Name:** ...` line,
/// all offsets relative to the start of `content`.
fn parse_field_header(content: &str) -> Option<(usize, &str, usize)> {
    let indent = content
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    let tail = content[indent..].strip_prefix("**")?;
    let close = tail.find(":**")?;
    let name = &tail[..close];
    if name.is_empty() || name.contains('*') || name.contains(':') {
        return None;
    }
    Some((indent, name, indent + 2 + close + 3))
}

// ------------------------------------------------------------------- the scan

struct Fence {
    byte: u8,
    len: usize,
    open_line: usize,
}

struct TaskBuilder {
    header_line: usize,
    checkbox: CheckboxState,
    checkbox_span: Span,
    inline_fields: Vec<InlineField>,
    stray_tokens: Vec<Span>,
    blocks: Vec<FieldBlock>,
    leading_indented_lines: Vec<usize>,
    /// One past the last line that belongs to the task.
    end: usize,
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

    /// `- [ ] #task` / `- [x] #task` / `- [X] #task` at column 0.
    fn parse_task_header(&self, line_idx: usize) -> Option<TaskBuilder> {
        let line = &self.lines[line_idx];
        let content = line.content.slice(self.raw);
        let rest = content.strip_prefix("- [")?;
        let checkbox = match *rest.as_bytes().first()? {
            b' ' => CheckboxState::Unchecked,
            b'x' => CheckboxState::LowerX,
            b'X' => CheckboxState::UpperX,
            _ => return None,
        };
        let after = rest.get(1..)?.strip_prefix("] #task")?;
        if !(after.is_empty() || after.starts_with(' ') || after.starts_with('\t')) {
            return None;
        }

        let start = line.content.start;
        let base = start + (content.len() - after.len());
        let bytes = after.as_bytes();
        let is_ws = |b: u8| b == b' ' || b == b'\t';
        let mut inline_fields = Vec::new();
        let mut stray_tokens = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            while i < bytes.len() && is_ws(bytes[i]) {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let tok_start = i;
            while i < bytes.len() && !is_ws(bytes[i]) {
                i += 1;
            }
            let token = &after[tok_start..i];
            let span = Span::new(base + tok_start, base + i);
            match token.find("::") {
                Some(sep)
                    if sep > 0
                        && sep + 2 < token.len()
                        && token.as_bytes()[..sep]
                            .iter()
                            .all(|&b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') =>
                {
                    inline_fields.push(InlineField {
                        key: token[..sep].to_string(),
                        value: token[sep + 2..].to_string(),
                        token_span: span,
                        value_span: Span::new(span.start + sep + 2, span.end),
                    });
                }
                _ => stray_tokens.push(span),
            }
        }

        Some(TaskBuilder {
            header_line: line_idx,
            checkbox,
            checkbox_span: Span::new(start + 2, start + 5),
            inline_fields,
            stray_tokens,
            blocks: Vec::new(),
            leading_indented_lines: Vec::new(),
            end: line_idx + 1,
        })
    }

    /// A blank or indented line under the open task: a new `**Field:**` block, or a
    /// continuation of the line right above. A field belongs to the task across blank
    /// lines; loose prose after one does not.
    fn task_line(&mut self, i: usize, content: &str) {
        let line = &self.lines[i];
        let raw = self.raw;
        let Some(task) = self.task.as_mut() else {
            return;
        };
        if let Some((indent, name, after_colon_off)) = parse_field_header(content) {
            let after_colon = line.content.start + after_colon_off;
            let value_start = if after_colon < line.content.end
                && raw.as_bytes().get(after_colon) == Some(&b' ')
            {
                after_colon + 1
            } else {
                after_colon
            };
            let value_span = Span::new(value_start, line.content.end);
            task.blocks.push(FieldBlock {
                kind: BlockKind::from_name(name),
                raw_name: name.to_string(),
                first_line: i,
                line_range: i..i + 1,
                indent_span: Span::new(line.content.start, line.content.start + indent),
                value_span,
                full_span: line.full,
                value: value_span.slice(raw).trim().to_string(),
            });
            task.end = i + 1;
            return;
        }
        if is_blank(content) || task.end != i {
            return;
        }
        task.end = i + 1;
        let text = content.trim();
        match task.blocks.last_mut() {
            Some(block) => {
                block.line_range.end = i + 1;
                block.full_span = Span::new(block.full_span.start, line.full.end);
                if !block.value.is_empty() {
                    block.value.push(' ');
                }
                block.value.push_str(text);
            }
            None => task.leading_indented_lines.push(i),
        }
    }

    /// Close the open task, if any.
    fn finish_task(&mut self) {
        let Some(builder) = self.task.take() else {
            return;
        };
        let end = builder.end;
        let blank_after = self
            .lines
            .get(end)
            .is_some_and(|line| is_blank(line.content.slice(self.raw)));
        let task = TaskBlock {
            header_line: builder.header_line,
            line_range: builder.header_line..end,
            span: Span::new(
                self.lines[builder.header_line].full.start,
                self.lines[end - 1].full.end,
            ),
            trailing_blank_line: blank_after.then_some(end),
            checkbox: builder.checkbox,
            checkbox_span: builder.checkbox_span,
            inline_fields: builder.inline_fields,
            stray_tokens: builder.stray_tokens,
            blocks: builder.blocks,
            leading_indented_lines: builder.leading_indented_lines,
        };
        if self.kind == DocumentKind::MonthlyLog
            && let Some(idx) = self.archived_entry
        {
            if let Some(LogEntry::Archived(archived)) = self.spans.log_entries.get_mut(idx)
                && archived.task.is_none()
            {
                archived.task = Some(task);
            }
            return;
        }
        self.spans.tasks.push(task);
    }
}

// ----------------------------------------------------------------- log events

fn parse_event(line_idx: usize, line: &LineMeta, content: &str) -> Option<LogEventLine> {
    let rest = content.strip_prefix("- ")?;
    if let Some(wip) = rest.strip_prefix("override-wip: ") {
        let parts: Vec<&str> = wip.split(EVENT_SEP).collect();
        if parts.len() < 3 {
            return None;
        }
        let (slug, date) = (parts[0], parts[parts.len() - 1]);
        let reason = parts[1..parts.len() - 1].join(EVENT_SEP);
        return Some(LogEventLine {
            line: line_idx,
            span: line.content,
            timestamp: date.to_string(),
            event: "override-wip".to_string(),
            slug: slug.to_string(),
            text: Some(reason),
        });
    }
    let parts: Vec<&str> = rest.split(EVENT_SEP).collect();
    if parts.len() < 3 || !is_timestamp(parts[0]) || parts[1].is_empty() || parts[2].is_empty() {
        return None;
    }
    let text = (parts.len() > 3).then(|| parts[3..].join(EVENT_SEP));
    Some(LogEventLine {
        line: line_idx,
        span: line.content,
        timestamp: parts[0].to_string(),
        event: parts[1].to_string(),
        slug: parts[2].to_string(),
        text,
    })
}

// ----------------------------------------------------------------- validation

/// The strict contract checks, in a fixed order; the first failure wins.
///
/// # Errors
/// The first [`CodecError`] found, in this order: conflict marker,
/// unterminated frontmatter, unterminated fence, orphaned block, duplicate
/// slug, duplicate inline field, missing `status::`.
pub fn validate_project(doc: &Document) -> Result<(), CodecError> {
    let spans = doc.span_table();
    if let Some(&line) = spans.conflict_marker_lines.first() {
        return Err(CodecError::ConflictMarker { line });
    }
    if spans
        .frontmatter
        .as_ref()
        .is_some_and(|f| f.close_line.is_none())
    {
        return Err(CodecError::UnterminatedFrontmatter { open_line: 1 });
    }
    if let Some(open_line) = spans.unterminated_fence {
        return Err(CodecError::UnterminatedFence { open_line });
    }
    if let Some(orphan) = spans.orphaned_blocks.first() {
        return Err(CodecError::UnterminatedBlock {
            line: orphan.line_no,
            detail: orphan.detail(),
        });
    }
    let mut first_seen: HashMap<&str, usize> = HashMap::new();
    for task in &spans.tasks {
        if let Some(slug) = task.slug() {
            let line = task.header_line + 1;
            if let Some(&first_line) = first_seen.get(slug) {
                return Err(CodecError::DuplicateSlug {
                    slug: slug.to_string(),
                    first_line,
                    second_line: line,
                });
            }
            first_seen.insert(slug, line);
        }
    }
    for task in &spans.tasks {
        for (i, field) in task.inline_fields.iter().enumerate() {
            if task.inline_fields[..i].iter().any(|f| f.key == field.key) {
                return Err(CodecError::DuplicateInlineField {
                    slug: task.slug().unwrap_or("-").to_string(),
                    key: field.key.clone(),
                    line: task.header_line + 1,
                });
            }
        }
    }
    for task in &spans.tasks {
        if task.status().is_none() {
            return Err(CodecError::MissingStatus {
                slug: task.slug().unwrap_or("-").to_string(),
                line: task.header_line + 1,
            });
        }
    }
    Ok(())
}
