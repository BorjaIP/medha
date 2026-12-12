//! The strict contract checks over an already parsed span table.

use std::collections::HashMap;

use crate::ledger::document::Document;
use crate::ledger::error::CodecError;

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
