use std::ffi::OsString;
use std::path::Path;

use crate::error::MedhaError;
use crate::harness;
use crate::ledger::{BlockKind, Document};
use crate::text_safety::safe_text;
use crate::verbs::{collapse, field_of};

pub fn refuse_high(priority: &str) -> Result<(), MedhaError> {
    if priority == "high" {
        return Err(MedhaError::Refusal(
            "--discovered-by: a discovered task is never priority high; a person raises it"
                .to_owned(),
        ));
    }
    Ok(())
}

pub fn archived(project_dir: &Path, slug: &str) -> bool {
    let heading = format!("## {slug}");
    std::fs::read_to_string(project_dir.join("archived.md"))
        .is_ok_and(|text| text.lines().any(|line| line.trim_end() == heading))
}

fn started_in(run: &str) -> Option<&str> {
    let rest = run.strip_prefix("started ")?;
    let stamp = rest.split(" · ").next()?.trim();
    (!stamp.is_empty()).then_some(stamp)
}

pub fn origin(
    doc: &Document,
    source: &str,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<String, MedhaError> {
    let task = doc.find_task(source)?.ok_or_else(|| {
        MedhaError::Refusal(format!("--discovered-by: task '{source}' does not exist"))
    })?;
    if task.status() != Some("in-progress") {
        return Err(MedhaError::Refusal(format!(
            "--discovered-by: task '{source}' is {}, not in-progress",
            match field_of(task, "status") {
                "" => "without a status",
                status => status,
            }
        )));
    }
    let run = task
        .last_block(&BlockKind::Run)
        .map_or("", |block| block.value.as_str());
    let var = |key: &str| {
        env(key)
            .map(|value| collapse(&value.to_string_lossy()))
            .filter(|value| !value.is_empty())
    };
    let ours = var("MEDHA_TASK").is_none_or(|task| task == source);
    let id = var("MEDHA_RUN")
        .filter(|_| ours)
        .or_else(|| started_in(run).map(str::to_owned))
        .map_or_else(|| "unknown".to_owned(), |id| safe_text(&id));
    let named = harness::type_in(run).unwrap_or_else(|| harness::detect(env));
    Ok(format!(
        "discovered by {source} · run {id} · {named} · {now}"
    ))
}
