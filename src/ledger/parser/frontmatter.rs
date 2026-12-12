//! The YAML frontmatter block and the scalar cleaning its values get.

use crate::ledger::line_index::{LineMeta, Span};
use crate::ledger::model::{FrontmatterBlock, FrontmatterField};

pub(super) fn parse_frontmatter(raw: &str, lines: &[LineMeta]) -> Option<FrontmatterBlock> {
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
