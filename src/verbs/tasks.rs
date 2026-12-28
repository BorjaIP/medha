use crate::ledger::{BlockKind, Document, TaskBlock};

#[must_use]
pub fn field_of<'a>(task: &'a TaskBlock, key: &str) -> &'a str {
    task.field(key).map_or("", |f| f.value.as_str())
}

#[must_use]
pub fn block_of<'a>(task: &'a TaskBlock, kind: &BlockKind) -> &'a str {
    task.block(kind).map_or("", |b| b.value.as_str())
}

#[must_use]
pub fn priority_rank(priority: &str) -> u8 {
    match priority {
        "high" => 0,
        "medium" => 1,
        "low" => 2,
        _ => 9,
    }
}

const OUTCOMES: [&str; 5] = ["passed", "ci", "failed", "budget-stop", "aborted"];

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

#[must_use]
pub fn outcome_in(text: &str) -> Option<&'static str> {
    let bytes = text.as_bytes();
    for (at, _) in text.match_indices("outcome") {
        if at > 0 && is_word_byte(bytes[at - 1]) {
            continue;
        }
        let rest = &text[at + "outcome".len()..];
        let word = rest.trim_start_matches(char::is_whitespace);
        if word.len() == rest.len() {
            continue;
        }
        for name in OUTCOMES {
            if let Some(after) = word.strip_prefix(name)
                && !after.bytes().next().is_some_and(is_word_byte)
            {
                return Some(name);
            }
        }
    }
    None
}

#[must_use]
pub fn outcome_of(task: &TaskBlock) -> Option<&'static str> {
    [BlockKind::Run, BlockKind::Note]
        .iter()
        .filter_map(|kind| task.last_block(kind))
        .find_map(|block| outcome_in(&block.value))
}

#[must_use]
pub fn blocker_satisfied(task: &TaskBlock) -> bool {
    match task.status() {
        Some("done") => true,
        Some("review") => outcome_of(task) == Some("passed"),
        _ => false,
    }
}

#[must_use]
pub fn split_blockers(task: &TaskBlock) -> (Vec<String>, Vec<String>) {
    let (mut slugs, mut external) = (Vec::new(), Vec::new());
    for entry in field_of(task, "blocked_by")
        .split(',')
        .filter(|entry| !entry.is_empty())
    {
        match entry.strip_prefix("external:") {
            Some(name) if !name.trim().is_empty() => external.push(name.trim().to_owned()),
            Some(_) => {}
            None => slugs.push(entry.to_owned()),
        }
    }
    (slugs, external)
}

#[must_use]
pub fn waiting_on(doc: &Document, task: &TaskBlock) -> Vec<String> {
    let (needs, outside) = split_blockers(task);
    needs
        .into_iter()
        .filter(|slug| {
            !doc.tasks()
                .iter()
                .any(|other| other.slug() == Some(slug) && blocker_satisfied(other))
        })
        .chain(outside.into_iter().map(|name| format!("external:{name}")))
        .collect()
}

#[must_use]
pub fn header_of<'a>(doc: &'a Document, task: &TaskBlock) -> &'a str {
    doc.line_index()
        .lines
        .get(task.header_line)
        .map_or("", |line| line.content.slice(doc.render()))
}

#[must_use]
pub fn next_attempt(doc: &Document, task: &TaskBlock) -> u64 {
    let backs: usize = task
        .blocks_of(&BlockKind::Run)
        .map(|block| {
            block
                .value_span
                .slice(doc.render())
                .matches("\u{b7} back:")
                .count()
        })
        .sum();
    (backs + task.blocks_of(&BlockKind::Rejected).count()) as u64 + 1
}
