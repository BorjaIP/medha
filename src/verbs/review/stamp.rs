use std::path::Path;

use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::verbs::verify::with_confidence;

pub(crate) fn after_trace(
    doc: &mut Document,
    slug: &str,
    judged_in: Option<&Path>,
) -> Result<(), MedhaError> {
    let run = doc
        .require_task(slug)?
        .last_block(&BlockKind::Run)
        .map(|block| block.value.clone())
        .filter(|run| run.contains("confidence "));
    let (Some(dir), Some(current)) = (judged_in, run) else {
        return Ok(());
    };
    let value = crate::score::of(dir, &current, doc.require_task(slug)?).value;
    doc.upsert_last_block(slug, BlockKind::Run, &with_confidence(&current, value))?;
    Ok(())
}
