use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDateTime;
use serde::Serialize;

use super::super::digest;
use super::{Env, Journal, MedhaError, VerbOutput};
use crate::clock::{Clock, parse_stamp};
use crate::config;
use crate::ledger::Document;
use crate::verbs::{dir_of, json_pretty, project_entries, slug_in_vault};

const UNKNOWN: &str = "unknown";

#[derive(Serialize)]
struct Row<'a> {
    project: &'a str,
    harness: &'a str,
    state: &'a str,
    #[serde(flatten)]
    run: Option<Run<'a>>,
}

#[derive(Serialize)]
struct Run<'a> {
    id: &'a str,
    mode: &'a str,
    slug: &'a str,
    phase: &'a str,
    age_minutes: Option<i64>,
    outcome: &'a str,
    spend: String,
    stop: &'a str,
    needs_person: &'a str,
    evidence: String,
}

impl Row<'_> {
    fn render(&self, out: &mut String) {
        out.push_str(&format!("{} {}", self.project, self.harness));
        if let Some(run) = &self.run {
            let age = run
                .age_minutes
                .map_or_else(|| UNKNOWN.into(), |n| format!("{n}m"));
            out.push_str(&format!(
                " {} {} {} {} phase={} age={age} outcome={} spend={} stop={} needs-person={} {}",
                run.id,
                run.mode,
                run.slug,
                self.state,
                run.phase,
                run.outcome,
                run.spend,
                run.stop,
                run.needs_person,
                run.evidence
            ));
        } else {
            out.push_str(" idle");
        }
        out.push('\n');
    }
}

fn digest_text(run: &Journal) -> Option<String> {
    if run.no_digest {
        return None;
    }
    let path = run
        .dir
        .join("notes")
        .join(format!("{}.md", digest::topic(&run.id)));
    let text = std::fs::read_to_string(path).ok()?;
    let field = |key: &str| text.lines().find_map(|line| line.strip_prefix(key));
    (field("Run ID: ")? == run.id && field("Start: ")? == run.started).then_some(text)
}

fn usage(run: &Journal, slug: &str) -> String {
    let entries: Vec<_> = run
        .spend
        .iter()
        .filter(|(task, _)| task == slug)
        .map(|(_, spend)| spend.clone())
        .collect();
    if entries.is_empty() {
        UNKNOWN.to_owned()
    } else {
        digest::spend(&entries)
    }
}

fn describe(run: &Journal, now: NaiveDateTime, mut emit: impl FnMut(&str, Run<'_>)) {
    let text = digest_text(run).unwrap_or_default();
    let mut tasks: BTreeMap<_, _> = run
        .workers
        .iter()
        .map(|(slug, phase, _)| (slug.as_str(), (phase.as_str(), UNKNOWN)))
        .collect();
    for row in text.lines().filter_map(|line| line.strip_prefix("| ")) {
        if let Some((slug, tail)) = row.split_once(" | ")
            && let Some((outcome, _)) = tail.split_once(" | ")
            && matches!(outcome, "review" | "blocked" | "skipped" | "in-progress")
        {
            tasks.entry(slug).or_insert((UNKNOWN, UNKNOWN)).1 = outcome;
        }
    }
    if tasks.is_empty() {
        let slug = run.goal.as_ref().map_or(UNKNOWN, |goal| goal.slug.as_str());
        tasks.insert(slug, ("start", UNKNOWN));
    }
    let stopped = run.stopped.split(" · ").next().unwrap_or_default();
    let age_minutes = parse_stamp(if run.finished { stopped } else { &run.started }, "run")
        .ok()
        .map(|time| (now - time).num_minutes().max(0));
    let state = run.state();
    for (slug, (phase, outcome)) in tasks {
        let state = match (state, phase) {
            ("finished", _) => "last",
            (_, "paused") => "paused",
            ("dead", _) => "interrupted",
            _ => "running",
        };
        let stop = if run.stopped.ends_with(" · abandoned") {
            "abandoned"
        } else if state == "running" {
            UNKNOWN
        } else {
            text.lines()
                .find_map(|line| line.strip_prefix("stop: "))
                .unwrap_or(UNKNOWN)
        };
        let needs_person = match outcome {
            "review" | "blocked" | "in-progress" => "yes",
            "skipped" => "no",
            _ => UNKNOWN,
        };
        emit(
            state,
            Run {
                id: &run.id,
                mode: if run.goal.is_some() { "goal" } else { "tasks" },
                slug,
                phase,
                age_minutes,
                outcome,
                spend: usage(run, slug),
                stop,
                needs_person,
                evidence: run.path().display().to_string(),
            },
        );
    }
}

fn label<'a>(run: &'a Journal, slug: &str) -> &'a str {
    run.labels
        .get(slug)
        .map(String::as_str)
        .or_else(|| run.harness.as_deref()?.split(',').next())
        .unwrap_or(UNKNOWN)
}

pub(in crate::verbs) fn report(
    vault: &Path,
    json: bool,
    clock: &dyn Clock,
    env: Env<'_>,
) -> Result<VerbOutput, MedhaError> {
    let drivers = config::read_drivers(env)?;
    let now = clock.now();
    let mut out = String::new();
    let mut rows = Vec::new();
    let mut emit = |row: Row<'_>| {
        if json {
            rows.push(serde_json::json!(row));
        } else {
            row.render(&mut out);
        }
    };
    for (folder, file) in project_entries(vault)? {
        let project = slug_in_vault(&Document::read_file(&file)?, &folder);
        let mut groups = BTreeMap::new();
        for driver in &drivers {
            groups.insert(driver.name.as_str(), Vec::new());
        }
        let runs = Journal::all(&dir_of(&file))?;
        for run in &runs {
            let mut labels: std::collections::BTreeSet<_> =
                run.workers.iter().map(|w| label(run, &w.0)).collect();
            if labels.is_empty() {
                labels.insert(label(run, ""));
            }
            for name in labels {
                groups.entry(name).or_default().push(run);
            }
        }
        for (harness, group) in groups {
            if group.is_empty() {
                emit(Row {
                    project: &project,
                    harness,
                    state: "idle",
                    run: None,
                });
            }
            let last = group
                .iter()
                .copied()
                .filter(|r| r.finished)
                .max_by_key(|r| (r.stopped.split(" · ").next(), r.created, &r.id));
            for run in group.iter().copied().filter(|r| !r.finished).chain(last) {
                describe(run, now, |state, task| {
                    if label(run, task.slug) != harness {
                        return;
                    }
                    emit(Row {
                        project: &project,
                        harness,
                        state,
                        run: Some(task),
                    });
                });
            }
        }
    }
    if json {
        out = json_pretty(&serde_json::json!({ "agents": rows }));
    }
    Ok(VerbOutput::new(out, String::new()))
}
