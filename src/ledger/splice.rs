//! The byte-splice writer: every mutation is a set of non-overlapping splices
//! against the raw text, applied in one left-to-right pass. Nothing is ever
//! serialized back from the tree, so untouched bytes survive verbatim.

use crate::ledger::document::Document;
use crate::ledger::error::CodecError;
use crate::ledger::line_index::{LineEol, Span};
use crate::ledger::model::{BlockKind, LogEntry, NewTask};

const STATUSES: [&str; 5] = ["backlog", "in-progress", "review", "done", "blocked"];

/// Replace `span` of the raw text with `replacement`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Splice {
    pub span: Span,
    pub replacement: String,
}

/// Apply non-overlapping splices to `raw` in one pass.
///
/// # Errors
/// [`CodecError::OverlappingSplice`] when a span is out of range, off a
/// character boundary, identical to another, or overlaps its predecessor.
pub fn apply_splices(raw: &str, mut splices: Vec<Splice>) -> Result<String, CodecError> {
    for s in &splices {
        let Span { start, end } = s.span;
        if start > end
            || end > raw.len()
            || !raw.is_char_boundary(start)
            || !raw.is_char_boundary(end)
        {
            return Err(CodecError::OverlappingSplice {
                first: s.span,
                second: s.span,
            });
        }
    }
    splices.sort_by_key(|s| (s.span.start, s.span.end));
    for pair in splices.windows(2) {
        let (prev, curr) = (&pair[0].span, &pair[1].span);
        if prev.end > curr.start || prev == curr {
            return Err(CodecError::OverlappingSplice {
                first: *prev,
                second: *curr,
            });
        }
    }

    let capacity = raw.len() + splices.iter().map(|s| s.replacement.len()).sum::<usize>();
    let mut out = String::with_capacity(capacity);
    let mut cursor = 0;
    for s in &splices {
        out.push_str(&raw[cursor..s.span.start]);
        out.push_str(&s.replacement);
        cursor = s.span.end;
    }
    out.push_str(&raw[cursor..]);
    Ok(out)
}

fn invalid(key: &str, reason: &str) -> CodecError {
    CodecError::InvalidFieldValue {
        key: key.to_string(),
        reason: reason.to_string(),
    }
}

/// Keys are `[a-z0-9_-]+`.
fn check_key(key: &str) -> Result<(), CodecError> {
    let ok = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(invalid(key, "key must be non-empty and match [a-z0-9_-]"))
    }
}

/// An inline `key::value` value: non-empty, no whitespace, no NUL.
fn check_token(key: &str, value: &str) -> Result<(), CodecError> {
    if value.is_empty() || value.bytes().any(|b| b.is_ascii_whitespace() || b == 0) {
        return Err(invalid(
            key,
            "value must be non-empty and contain no whitespace or NUL",
        ));
    }
    Ok(())
}

/// A single line of text: no CR, LF or NUL.
fn check_line(key: &str, value: &str) -> Result<(), CodecError> {
    if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return Err(invalid(key, "value must be a single line without NUL"));
    }
    Ok(())
}

/// An unknown block name is written between `**` and `:**`, so it must survive a re-parse.
fn check_block_kind(kind: &BlockKind) -> Result<(), CodecError> {
    match kind {
        BlockKind::Unknown(name)
            if name.is_empty()
                || name
                    .bytes()
                    .any(|b| matches!(b, b'*' | b':' | b'\r' | b'\n' | 0)) =>
        {
            Err(invalid(
                name,
                "block name must be non-empty without *, :, CR, LF or NUL",
            ))
        }
        _ => Ok(()),
    }
}

fn is_kebab(slug: &str) -> bool {
    !slug.is_empty()
        && slug.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

fn block_line(indent: &str, kind: &BlockKind, value: &str) -> String {
    if value.is_empty() {
        format!("{indent}**{}:**", kind.canonical_name())
    } else {
        format!("{indent}**{}:** {value}", kind.canonical_name())
    }
}

impl Document {
    fn commit(&mut self, splices: Vec<Splice>) -> Result<(), CodecError> {
        let next = apply_splices(&self.raw, splices)?;
        self.reindex(next);
        Ok(())
    }

    fn line_is_blank(&self, idx: usize) -> bool {
        self.lines.lines.get(idx).is_some_and(|l| {
            l.content
                .slice(&self.raw)
                .bytes()
                .all(|b| b == b' ' || b == b'\t')
        })
    }

    /// The splice that adds `new_line` as a new line after line `line_idx`,
    /// using the file's dominant EOL and never adding a final newline the file
    /// did not have.
    #[must_use]
    pub fn insert_line_after(&self, line_idx: usize, new_line: &str) -> Splice {
        let eol = self.lines.dominant_eol.as_str();
        match self.lines.lines.get(line_idx) {
            Some(anchor) if anchor.eol != LineEol::None => Splice {
                span: Span::new(anchor.full.end, anchor.full.end),
                replacement: format!("{new_line}{eol}"),
            },
            Some(anchor) => Splice {
                span: Span::new(anchor.full.end, anchor.full.end),
                replacement: format!("{eol}{new_line}"),
            },
            None => Splice {
                span: Span::new(self.raw.len(), self.raw.len()),
                replacement: format!("{eol}{new_line}"),
            },
        }
    }

    /// Set `key::new_value` on the task's `#task` line. `Ok(false)` when the
    /// value is already there.
    ///
    /// # Errors
    /// Invalid key/value, unknown task, a repeated key, or a missing `status::`.
    pub fn set_inline_field(
        &mut self,
        slug: &str,
        key: &str,
        new_value: &str,
    ) -> Result<bool, CodecError> {
        check_key(key)?;
        check_token(key, new_value)?;
        let task = self.require_task(slug)?;
        let line = task.header_line + 1;
        let (first, repeated) = {
            let mut matches = task.fields(key);
            (matches.next(), matches.next().is_some())
        };
        if repeated {
            return Err(CodecError::DuplicateInlineField {
                slug: slug.to_string(),
                key: key.to_string(),
                line,
            });
        }
        let splice = match first {
            Some(field) if field.value == new_value => return Ok(false),
            Some(field) => Splice {
                span: field.value_span,
                replacement: new_value.to_string(),
            },
            None if key == "status" => {
                return Err(CodecError::MissingStatus {
                    slug: slug.to_string(),
                    line,
                });
            }
            None => {
                let end = self.lines.lines[task.header_line].content.end;
                Splice {
                    span: Span::new(end, end),
                    replacement: format!(" {key}::{new_value}"),
                }
            }
        };
        self.commit(vec![splice])?;
        Ok(true)
    }

    /// Tick or untick the task's checkbox. `Ok(false)` when it already matches,
    /// so `[X]` stays `[X]`.
    ///
    /// # Errors
    /// [`CodecError::TaskNotFound`] and the duplicate-slug lookup errors.
    pub fn set_checkbox(&mut self, slug: &str, checked: bool) -> Result<bool, CodecError> {
        let task = self.require_task(slug)?;
        if task.checkbox.is_checked() == checked {
            return Ok(false);
        }
        let splice = Splice {
            span: task.checkbox_span,
            replacement: if checked { "[x]" } else { "[ ]" }.to_string(),
        };
        self.commit(vec![splice])?;
        Ok(true)
    }

    /// Set `status::` and keep the checkbox in step, in one splice pass.
    ///
    /// # Errors
    /// An invalid status (exit 2), an unknown task, a missing or repeated
    /// `status::` (exit 4).
    pub fn set_status(&mut self, slug: &str, new_status: &str) -> Result<bool, CodecError> {
        if !STATUSES.contains(&new_status) {
            return Err(invalid(
                "status",
                "must be one of backlog, in-progress, review, done, blocked",
            ));
        }
        let task = self.require_task(slug)?;
        let line = task.header_line + 1;
        let (first, repeated) = {
            let mut statuses = task.fields("status");
            (statuses.next(), statuses.next().is_some())
        };
        let Some(status) = first else {
            return Err(CodecError::MissingStatus {
                slug: slug.to_string(),
                line,
            });
        };
        if repeated {
            return Err(CodecError::DuplicateInlineField {
                slug: slug.to_string(),
                key: "status".to_string(),
                line,
            });
        }
        let mut splices = Vec::new();
        if status.value != new_status {
            splices.push(Splice {
                span: status.value_span,
                replacement: new_status.to_string(),
            });
        }
        let done = new_status == "done";
        if done != task.checkbox.is_checked() {
            splices.push(Splice {
                span: task.checkbox_span,
                replacement: if done { "[x]" } else { "[ ]" }.to_string(),
            });
        }
        if splices.is_empty() {
            return Ok(false);
        }
        self.commit(splices)?;
        Ok(true)
    }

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

    /// Add a whole task at the end of the `## Tasks` section.
    ///
    /// # Errors
    /// An invalid slug, key or value, or a slug already in the document.
    pub fn insert_task(&mut self, task: &NewTask) -> Result<(), CodecError> {
        if !is_kebab(&task.slug) {
            return Err(invalid(
                "slug",
                "must be kebab-case: [a-z0-9]+(-[a-z0-9]+)*",
            ));
        }
        if let Some(existing) = self
            .spans
            .tasks
            .iter()
            .find(|t| t.slug() == Some(task.slug.as_str()))
        {
            let line = existing.header_line + 1;
            return Err(CodecError::DuplicateSlug {
                slug: task.slug.clone(),
                first_line: line,
                second_line: line,
            });
        }
        if !STATUSES.contains(&task.status.as_str()) {
            return Err(invalid("status", "must be one of the five statuses"));
        }
        for (key, value) in [
            ("owner", &task.owner),
            ("status", &task.status),
            ("priority", &task.priority),
            ("type", &task.task_type),
        ] {
            check_token(key, value)?;
        }
        for (i, (key, value)) in task.extra_fields.iter().enumerate() {
            check_key(key)?;
            let reserved = matches!(
                key.as_str(),
                "owner" | "status" | "priority" | "type" | "slug"
            );
            if reserved || task.extra_fields[..i].iter().any(|(k, _)| k == key) {
                return Err(invalid(key, "key is already set on the task"));
            }
            check_token(key, value)?;
        }
        for (kind, value) in &task.blocks {
            check_block_kind(kind)?;
            check_line(kind.canonical_name(), value)?;
        }

        let eol = self.lines.dominant_eol.as_str();
        let mut rendered = format!(
            "- [{}] #task owner::{} status::{} priority::{} type::{} slug::{}",
            if task.status == "done" { "x" } else { " " },
            task.owner,
            task.status,
            task.priority,
            task.task_type,
            task.slug
        );
        for (key, value) in &task.extra_fields {
            rendered.push_str(&format!(" {key}::{value}"));
        }
        for (kind, value) in &task.blocks {
            rendered.push_str(eol);
            rendered.push_str(&block_line("  ", kind, value));
        }

        let splice = self.task_insertion(&rendered);
        self.commit(vec![splice])
    }

    /// Where and how the rendered task goes; see `insert_task`.
    fn task_insertion(&self, rendered: &str) -> Splice {
        let eol = self.lines.dominant_eol.as_str();
        let lines = &self.lines.lines;
        let end = self.raw.len();
        let at = |pos: usize, text: String| Splice {
            span: Span::new(pos, pos),
            replacement: text,
        };

        let tasks_section = self
            .spans
            .sections
            .iter()
            .find(|s| matches!(s.kind, crate::ledger::model::SectionKind::Tasks));
        let Some(section) = tasks_section else {
            let last_nb = (0..lines.len()).rev().find(|&i| !self.line_is_blank(i));
            return match last_nb {
                None => {
                    let tail = if self.lines.trailing_newline { eol } else { "" };
                    at(end, format!("## Tasks{eol}{eol}{rendered}{tail}"))
                }
                Some(i) if lines[i].eol != LineEol::None => at(
                    lines[i].full.end,
                    format!("{eol}## Tasks{eol}{eol}{rendered}{eol}"),
                ),
                Some(_) => at(end, format!("{eol}{eol}## Tasks{eol}{eol}{rendered}")),
            };
        };

        let last_nb = section
            .line_range
            .clone()
            .rev()
            .find(|&i| !self.line_is_blank(i))
            .unwrap_or(section.heading_line);
        let next = last_nb + 1;
        let has_blank_after = next < lines.len() && self.line_is_blank(next);
        let needs_trailing_blank = next < lines.len() && !has_blank_after;

        // `## Tasks` followed by exactly one blank line: land after that blank
        // line so the section never gets a double blank line.
        if last_nb == section.heading_line && has_blank_after && lines[next].eol != LineEol::None {
            let after_blank_is_content = next + 1 < lines.len() && !self.line_is_blank(next + 1);
            let tail = if after_blank_is_content {
                format!("{eol}{eol}")
            } else {
                eol.to_string()
            };
            return at(lines[next].full.end, format!("{rendered}{tail}"));
        }
        if lines[last_nb].eol == LineEol::None {
            return at(end, format!("{eol}{eol}{rendered}"));
        }
        let tail = if needs_trailing_blank { eol } else { "" };
        at(
            lines[last_nb].full.end,
            format!("{eol}{rendered}{eol}{tail}"),
        )
    }

    /// Remove the task and return its bytes verbatim. One trailing blank line
    /// goes with it.
    ///
    /// # Errors
    /// [`CodecError::TaskNotFound`] and the duplicate-slug lookup errors.
    pub fn remove_task(&mut self, slug: &str) -> Result<String, CodecError> {
        let task = self.require_task(slug)?;
        let removed = task.span.slice(&self.raw).to_string();
        let mut del_start = task.span.start;
        let del_end = task
            .trailing_blank_line
            .map_or(task.span.end, |b| self.lines.lines[b].full.end);
        if !self.lines.trailing_newline && del_end == self.raw.len() && task.header_line > 0 {
            // The file had no final newline: strip the separator before the
            // task too, so the new last line stays unterminated.
            let mut prev = task.header_line - 1;
            while prev > 0 && self.line_is_blank(prev) {
                prev -= 1;
            }
            del_start = self.lines.lines[prev].content.end;
        }
        self.commit(vec![Splice {
            span: Span::new(del_start, del_end),
            replacement: String::new(),
        }])?;
        Ok(removed)
    }

    /// Replace the task with `lines`, returning its bytes verbatim.
    ///
    /// # Errors
    /// [`CodecError::TaskNotFound`], the duplicate-slug lookup errors and a
    /// splice that would overlap.
    pub fn stub_task(&mut self, slug: &str, lines: &[String]) -> Result<String, CodecError> {
        let task = self.require_task(slug)?;
        let removed = task.span.slice(&self.raw).to_string();
        let span = task.span;
        let at_eof = span.end == self.raw.len() && !self.lines.trailing_newline;
        let eol = self.lines.dominant_eol.as_str().to_owned();
        let mut replacement = lines.join(&eol);
        if !at_eof {
            replacement.push_str(&eol);
        }
        self.commit(vec![Splice { span, replacement }])?;
        Ok(removed)
    }

    /// Append one event line to a monthly log.
    ///
    /// # Errors
    /// [`CodecError::InvalidFieldValue`] if `line` is not a single line.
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

    /// Append a `## <timestamp> · archived · <slug>` section holding the task
    /// block, separated from the previous content by one blank line.
    ///
    /// # Errors
    /// [`CodecError::AlreadyArchived`] when the slug is already archived, or
    /// [`CodecError::InvalidFieldValue`] for a multi-line timestamp or slug.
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
