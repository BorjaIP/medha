//! `**Before you start:**`: up to five questions asked and answered before the first write.
//!
//! Each one is a `**Question:** <question> · answer: <answer>` line on the task, so the gaps
//! the brief had travel with the receipt and the reviewer can quote what was decided.

use std::path::Path;

use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, Splice, TaskBlock, apply_splices};
use crate::text_safety::safe_text;
use crate::verbs::{commit, one_line};

const MAX_QUESTIONS: usize = 5;
const ANSWER: &str = " · answer: ";
const ASK: &str = "--ask \"<question>\" --answer \"<answer>\"";

fn question() -> BlockKind {
    BlockKind::Unknown("Question".to_owned())
}

fn question_of(value: &str) -> &str {
    value.split(ANSWER).next().unwrap_or(value).trim()
}

/// Every `**Question:**` of the task, with its answer when it has one.
#[must_use]
pub(crate) fn asked(task: &TaskBlock) -> Vec<(String, Option<String>)> {
    let kind = question();
    task.blocks_of(&kind)
        .map(|block| {
            let answer = block
                .value
                .split_once(ANSWER)
                .map(|(_, answer)| answer.trim())
                .filter(|answer| !answer.is_empty());
            (
                question_of(&block.value).to_owned(),
                answer.map(str::to_owned),
            )
        })
        .collect()
}

/// Write each `--ask` with the `--answer` in its position. A question the task already carries
/// is rewritten in place, so answering it later does not add a second line.
///
/// # Errors
/// [`MedhaError::Usage`] for an answer without its question, an empty question or more than five.
pub(crate) fn record(
    doc: &mut Document,
    slug: &str,
    asks: &[String],
    answers: &[String],
) -> Result<(), MedhaError> {
    if answers.len() > asks.len() {
        return Err(MedhaError::Usage(
            "every --answer needs the --ask it answers".to_owned(),
        ));
    }
    for (index, ask) in asks.iter().enumerate() {
        let asked_now = safe_text(&one_line(ask, true));
        if asked_now.is_empty() || asked_now.contains(ANSWER) {
            return Err(MedhaError::Usage(format!(
                "--ask needs a question, without '{}'",
                ANSWER.trim()
            )));
        }
        let answer = answers
            .get(index)
            .map(|text| safe_text(&one_line(text, true)))
            .filter(|text| !text.is_empty());
        let kind = question();
        let existing = doc
            .require_task(slug)?
            .blocks_of(&kind)
            .find(|block| question_of(&block.value) == asked_now)
            .map(|block| block.value_span);
        match (existing, answer) {
            (Some(_), None) => {}
            (Some(span), Some(answer)) => {
                let replacement = format!("{asked_now}{ANSWER}{answer}");
                let raw = apply_splices(doc.render(), vec![Splice { span, replacement }])?;
                *doc = Document::parse(raw)?;
            }
            (None, answer) => {
                let value = answer.map_or_else(
                    || asked_now.clone(),
                    |answer| format!("{asked_now}{ANSWER}{answer}"),
                );
                doc.append_block(slug, kind, &value)?;
            }
        }
    }
    let count = asked(doc.require_task(slug)?).len();
    if count > MAX_QUESTIONS {
        return Err(MedhaError::Usage(format!(
            "{slug} would carry {count} questions; ask up to {MAX_QUESTIONS}"
        )));
    }
    Ok(())
}

/// Refuse to claim a task that asks for questions and has none, or has one left unanswered.
/// The questions asked so far are written first: the refusal is the record of what is open.
///
/// # Errors
/// [`MedhaError::Conflict`] with the count of unanswered questions.
pub(crate) fn gate(
    file: &Path,
    before: &[u8],
    doc: &Document,
    slug: &str,
) -> Result<(), MedhaError> {
    let task = doc.require_task(slug)?;
    let wanted = task
        .block(&BlockKind::Unknown("Before you start".to_owned()))
        .is_some();
    let asked = asked(task);
    let open = asked.iter().filter(|(_, answer)| answer.is_none()).count();
    let refusal = if open > 0 {
        format!(
            "{slug}: {open} of {} question(s) unanswered; answer them before the work: \
             medha start {slug} {ASK}",
            asked.len()
        )
    } else if wanted && asked.is_empty() {
        format!(
            "{slug} asks for up to {MAX_QUESTIONS} questions before the work: medha start {slug} {ASK}"
        )
    } else {
        return Ok(());
    };
    if doc.render_bytes() != before {
        commit(file, doc.render_bytes(), Some(before))?;
    }
    Err(MedhaError::Conflict(refusal))
}
