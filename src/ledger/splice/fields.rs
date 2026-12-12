use super::{STATUSES, Splice, check_key, check_token, invalid};
use crate::ledger::document::Document;
use crate::ledger::error::CodecError;
use crate::ledger::line_index::Span;

impl Document {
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
}
