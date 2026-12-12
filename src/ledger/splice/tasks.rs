use super::{
    STATUSES, Splice, block_line, check_block_kind, check_key, check_line, check_token, invalid,
    is_kebab,
};
use crate::ledger::document::Document;
use crate::ledger::error::CodecError;
use crate::ledger::line_index::{LineEol, Span};
use crate::ledger::model::NewTask;

impl Document {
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
}
