//! Section headings: `## Tasks`, `## Notes` and the archived-task form.

use super::EVENT_SEP;
use super::lines::is_timestamp;
use crate::ledger::model::SectionKind;

pub(super) fn classify_section(heading: &str) -> SectionKind {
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
