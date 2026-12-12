use super::{Splice, block_line, check_block_kind, check_line};
use crate::ledger::document::Document;
use crate::ledger::error::CodecError;
use crate::ledger::line_index::Span;
use crate::ledger::model::BlockKind;

impl Document {
    /// Add a `**Kind:** value` line to the task, after the last block that
    /// does not rank above it in the canonical order.
    ///
    /// # Errors
    /// A multi-line value, or an unknown task.
    pub fn append_block(
        &mut self,
        slug: &str,
        kind: BlockKind,
        value: &str,
    ) -> Result<(), CodecError> {
        check_block_kind(&kind)?;
        check_line(kind.canonical_name(), value)?;
        let task = self.require_task(slug)?;
        let rank = kind.slot_rank();
        let anchor = task
            .blocks
            .iter()
            .rfind(|b| b.kind.slot_rank() <= rank)
            .map_or_else(
                || {
                    task.leading_indented_lines
                        .last()
                        .copied()
                        .unwrap_or(task.header_line)
                },
                |b| b.line_range.end - 1,
            );
        let indent = task
            .blocks
            .first()
            .map_or("  ", |b| b.indent_span.slice(&self.raw));
        let text = block_line(indent, &kind, value);
        let splice = self.insert_line_after(anchor, &text);
        self.commit(vec![splice])
    }

    /// Rewrite the first `**Kind:**` block's value, or append the block when
    /// the task has none. `Ok(false)` when nothing changed.
    ///
    /// # Errors
    /// A multi-line value, or an unknown task.
    pub fn upsert_block(
        &mut self,
        slug: &str,
        kind: BlockKind,
        value: &str,
    ) -> Result<bool, CodecError> {
        check_block_kind(&kind)?;
        check_line(kind.canonical_name(), value)?;
        let task = self.require_task(slug)?;
        let Some(block) = task.block(&kind) else {
            self.append_block(slug, kind, value)?;
            return Ok(true);
        };
        if block.line_range.len() == 1 && block.value == value {
            return Ok(false);
        }
        let mut start = block.value_span.start;
        if value.is_empty() && self.raw[..start].ends_with("** ") {
            start -= 1;
        }
        let last = &self.lines.lines[block.line_range.end - 1];
        let end = if block.line_range.len() == 1 {
            block.value_span.end
        } else {
            last.content.end
        };
        let glue = if !value.is_empty() && self.raw[..start].ends_with(":**") {
            " "
        } else {
            ""
        };
        let replacement = format!("{glue}{value}");
        if self.raw[start..end] == replacement {
            return Ok(false);
        }
        self.commit(vec![Splice {
            span: Span::new(start, end),
            replacement,
        }])?;
        Ok(true)
    }
}
