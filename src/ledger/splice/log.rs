use super::{Splice, check_line};
use crate::ledger::document::Document;
use crate::ledger::error::CodecError;
use crate::ledger::line_index::Span;
use crate::ledger::model::LogEntry;

impl Document {
    pub fn append_log_event(&mut self, line: &str) -> Result<(), CodecError> {
        check_line("event", line)?;
        let splice = if self.lines.lines.is_empty() {
            Splice {
                span: Span::new(self.raw.len(), self.raw.len()),
                replacement: line.to_string(),
            }
        } else {
            self.insert_line_after(self.lines.lines.len() - 1, line)
        };
        self.commit(vec![splice])
    }

    pub fn append_archived_task(
        &mut self,
        timestamp: &str,
        slug: &str,
        raw_task_block: &str,
    ) -> Result<(), CodecError> {
        check_line("timestamp", timestamp)?;
        check_line("slug", slug)?;
        if let Some(offset) = raw_task_block.bytes().position(|b| b == 0) {
            return Err(CodecError::NulByte {
                byte_offset: offset,
            });
        }
        let archived = self.spans.log_entries.iter().any(|e| match e {
            LogEntry::Archived(section) => section.slug == slug,
            LogEntry::Event(_) => false,
        });
        if archived {
            return Err(CodecError::AlreadyArchived {
                slug: slug.to_string(),
            });
        }

        let eol = self.lines.dominant_eol.as_str();
        let block = raw_task_block
            .trim_end_matches(['\r', '\n'])
            .split('\n')
            .map(|l| l.trim_end_matches('\r'))
            .collect::<Vec<_>>()
            .join(eol);
        let heading = format!("## {timestamp} · archived · {slug}");
        let last_non_empty = self
            .lines
            .lines
            .last()
            .is_some_and(|l| !l.content.slice(&self.raw).trim().is_empty());
        let text = if self.lines.trailing_newline {
            let prefix = if last_non_empty { eol } else { "" };
            format!("{prefix}{heading}{eol}{block}{eol}{eol}")
        } else if self.lines.lines.is_empty() {
            format!("{heading}{eol}{block}{eol}")
        } else if last_non_empty {
            format!("{eol}{eol}{heading}{eol}{block}")
        } else {
            format!("{eol}{heading}{eol}{block}")
        };
        self.commit(vec![Splice {
            span: Span::new(self.raw.len(), self.raw.len()),
            replacement: text,
        }])
    }
}
