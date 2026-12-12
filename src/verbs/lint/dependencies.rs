//! `medha lint`'s dependency pass: every `blocked_by::` names a task and no cycle hides one.

use std::collections::HashSet;

use super::report::{Finding, Kind};
use super::text::{block_value, task_prefix};
use crate::verbs::outcome_in;

/// A task line as the dependency pass sees it: no fence or frontmatter awareness.
struct Entry {
    line: usize,
    slug: String,
    deps: String,
    status: String,
    has_outcome: bool,
    failed: bool,
}

/// The first non-empty run of `accept` characters after `key` on the line.
fn value_after(line: &str, key: &str, accept: impl Fn(char) -> bool) -> String {
    line.match_indices(key)
        .map(|(at, found)| {
            line[at + found.len()..]
                .chars()
                .take_while(|c| accept(*c))
                .collect::<String>()
        })
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

/// A blocked_by naming nothing, or a cycle, makes "ready" a lie.
pub(super) fn dependencies(lines: &[&str]) -> Vec<Finding> {
    let slug_char = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let mut entries: Vec<Entry> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if task_prefix(line).is_some() {
            entries.push(Entry {
                line: index + 1,
                slug: value_after(line, "slug::", slug_char),
                deps: value_after(line, "blocked_by::", |c| c != ' '),
                status: value_after(line, "status::", |c| c.is_ascii_lowercase() || c == '-'),
                has_outcome: false,
                failed: false,
            });
        } else if let Some(entry) = entries.last_mut()
            && block_value(line, "Run").is_some()
        {
            entry.has_outcome |= outcome_in(line).is_some();
            entry.failed = outcome_in(line) == Some("failed");
        }
    }
    let known: HashSet<&str> = entries
        .iter()
        .map(|e| e.slug.as_str())
        .filter(|slug| !slug.is_empty())
        .collect();
    let awaited: HashSet<&str> = entries
        .iter()
        .filter(|e| !e.deps.is_empty())
        .flat_map(|e| e.deps.split(','))
        .collect();

    let mut found: Vec<Finding> = Vec::new();
    for entry in entries.iter().filter(|e| !e.deps.is_empty()) {
        for dep in entry.deps.split(',') {
            if dep == entry.slug {
                found.push((
                    entry.line,
                    format!("task {} is blocked_by itself", entry.slug),
                    Kind::Error,
                ));
            } else if !dep.starts_with("external:") && !known.contains(dep) {
                found.push((
                    entry.line,
                    format!(
                        "{} is blocked_by {dep}, which is not a task in this project",
                        entry.slug
                    ),
                    Kind::Error,
                ));
            }
        }
    }
    let mut warned: Vec<Finding> = Vec::new();
    for entry in entries.iter().filter(|e| e.status == "review") {
        if !entry.has_outcome && awaited.contains(entry.slug.as_str()) {
            warned.push((entry.line, format!("{} is in review with no outcome, so nothing blocked by it can start (medha verify)", entry.slug), Kind::Warning));
        } else if entry.failed {
            found.push((entry.line, format!("{} is in review with a failed outcome; a review of known-broken work is a claim, not a verdict", entry.slug), Kind::Error));
        }
    }
    let mut resolved: HashSet<&str> = entries
        .iter()
        .filter(|e| e.deps.is_empty())
        .map(|e| e.slug.as_str())
        .collect();
    loop {
        let before = resolved.len();
        for entry in entries.iter().filter(|e| !e.slug.is_empty()) {
            if !resolved.contains(entry.slug.as_str())
                && entry
                    .deps
                    .split(',')
                    .all(|dep| !known.contains(dep) || resolved.contains(dep))
            {
                resolved.insert(&entry.slug);
            }
        }
        if resolved.len() == before {
            break;
        }
    }
    for entry in entries
        .iter()
        .filter(|e| !e.slug.is_empty() && !resolved.contains(e.slug.as_str()))
    {
        found.push((
            entry.line,
            format!("dependency cycle includes {}", entry.slug),
            Kind::Error,
        ));
    }
    found.extend(warned);
    found
}
