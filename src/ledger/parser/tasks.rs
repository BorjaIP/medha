//! `- [ ] #task` headers, their inline fields, and the `**Field:**` blocks below.

use crate::ledger::line_index::Span;
use crate::ledger::model::{
    BlockKind, CheckboxState, DocumentKind, FieldBlock, InlineField, LogEntry, TaskBlock,
};

use super::Scan;
use super::lines::is_blank;

/// `(indent_len, name, offset_after_colon)` for an `  **Name:** ...` line,
/// all offsets relative to the start of `content`.
pub(super) fn parse_field_header(content: &str) -> Option<(usize, &str, usize)> {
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

pub(super) struct TaskBuilder {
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

impl Scan<'_> {
    /// `- [ ] #task` / `- [x] #task` / `- [X] #task` at column 0.
    pub(super) fn parse_task_header(&self, line_idx: usize) -> Option<TaskBuilder> {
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
    pub(super) fn task_line(&mut self, i: usize, content: &str) {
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
    pub(super) fn finish_task(&mut self) {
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
