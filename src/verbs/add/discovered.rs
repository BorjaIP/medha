use std::ffi::OsString;
use std::path::Path;

use crate::discovered_limits::Limits;
use crate::error::MedhaError;
use crate::harness;
use crate::ledger::{BlockKind, Document};
use crate::text_safety::safe_text;
use crate::verbs::log::{Prepared, append_event_locked, prepare_event};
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

pub fn owner(configured: &str, requested: Option<&str>) -> Result<String, MedhaError> {
    if configured == "agent" {
        return Ok(requested.unwrap_or("agent").to_owned());
    }
    if requested == Some("agent") {
        return Err(MedhaError::Refusal(
            "--discovered-by: --owner agent requires discovered-owner: agent in loop.md".to_owned(),
        ));
    }
    Ok("me".to_owned())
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

pub(crate) fn parts(origin: &str) -> Option<(&str, &str)> {
    let mut fields = origin.strip_prefix("discovered by ")?.split(" · ");
    let source = fields.next()?;
    let run = fields.next()?.strip_prefix("run ")?;
    Some((source, run))
}

fn capped(doc: &Document, origin: &str, limits: &Limits) -> Option<(String, String)> {
    let (source, run) = parts(origin)?;
    let (mut by_task, mut by_run) = (0u32, 0u32);
    for task in doc.tasks() {
        for block in task.blocks_of(&BlockKind::Origin) {
            let Some((other, other_run)) = parts(&block.value) else {
                continue;
            };
            by_task += u32::from(other == source);
            by_run += u32::from(run != "unknown" && other_run == run);
        }
    }
    if by_task >= limits.per_task {
        let cap = limits.per_task;
        let text = format!("per-task cap {cap} reached by {source} in run {run}");
        return Some((
            format!(
                "--discovered-by: per-task cap of {cap} reached: '{source}' already discovered {by_task} (discovered: {cap}/{} in loop.md)",
                limits.per_run
            ),
            text,
        ));
    }
    if by_run >= limits.per_run {
        let cap = limits.per_run;
        let text = format!("per-run cap {cap} reached in run {run}");
        return Some((
            format!(
                "--discovered-by: per-run cap of {cap} reached: run {run} already discovered {by_run} (discovered: {}/{cap} in loop.md)",
                limits.per_task
            ),
            text,
        ));
    }
    None
}

pub fn refuse_capped(
    doc: &Document,
    origin: &str,
    limits: &Limits,
    project_dir: &Path,
    slug: &str,
    now: &str,
) -> Result<(), MedhaError> {
    let Some((message, text)) = capped(doc, origin, limits) else {
        return Ok(());
    };
    if let Prepared::Line { line, .. } = prepare_event(now, "discovered-capped", slug, Some(&text))
    {
        let _ = append_event_locked(project_dir, now.get(..7).unwrap_or(now), &line);
    }
    Err(MedhaError::Refusal(message))
}
