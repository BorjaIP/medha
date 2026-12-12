//! The `- <timestamp> Â· <event> Â· <slug>` log lines.

use super::EVENT_SEP;
use super::lines::is_timestamp;
use crate::ledger::line_index::LineMeta;
use crate::ledger::model::LogEventLine;

pub(super) fn parse_event(line_idx: usize, line: &LineMeta, content: &str) -> Option<LogEventLine> {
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
