use std::ffi::OsString;

use crate::cli::{Cli, DoneArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::text_safety::safe_text;
use crate::verbs::log::append_event_locked;
use crate::verbs::{
    Target, VerbOutput, block_of, commit, findings, one_line, project_name, read_snapshot, stamp,
};

use super::git::{note_repo, verdict_is_stale};
use super::merged;
use super::runline::{normalize_words, outcome_of, sha_of};
use super::{Report, append_lessons, end_open_run, optional_text, snapshot};

#[allow(clippy::too_many_lines)]
pub(super) fn close_task(
    cli: &Cli,
    args: &DoneArgs,
    target: &Target,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let trace_arg = optional_text(args.trace.as_ref(), false);
    let run_arg = optional_text(args.run.as_ref(), false);
    let note_arg = optional_text(args.note.as_ref(), false);
    let lesson_arg = args.lesson.as_ref().map(|text| one_line(text, true));
    let now = stamp(clock);

    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let seen = snapshot(&doc, slug)?;
    let project = project_name(&doc, project_dir);

    let report = |human: String, changed, lesson_recorded, log_written, stderr| {
        Report {
            cli,
            target,
            project: project.clone(),
            status: "done",
            human,
            changed,
            lesson_recorded,
            log_written,
            stderr,
        }
        .finish()
    };

    if seen.status == "done" && seen.checked {
        return Ok(report(
            format!("{slug}: already done"),
            false,
            false,
            false,
            String::new(),
        ));
    }

    let agent = seen.owner != "me";
    if args.merged.is_some() {
        if !matches!(
            seen.status.as_str(),
            "backlog" | "in-progress" | "review" | "blocked"
        ) {
            return Err(MedhaError::Contract(format!(
                "{slug} cannot be closed from status {}",
                seen.status
            )));
        }
    } else if agent {
        if seen.status != "review" {
            return Err(MedhaError::Contract(format!(
                "{slug} is not in review (status is {})",
                seen.status
            )));
        }
    } else if !matches!(seen.status.as_str(), "backlog" | "in-progress" | "review") {
        return Err(MedhaError::Contract(format!(
            "{slug} cannot be closed from status {}",
            seen.status
        )));
    }

    let prs = findings::prs_in_task(doc.require_task(slug)?);
    if let Some(open) = findings::open_in(project_dir, &prs)? {
        return Err(MedhaError::Findings(open.sentence()));
    }

    let landed = args
        .merged
        .map(|number| merged::proof(&doc, slug, project_dir, number, env))
        .transpose()?;
    let trace_arg = match (args.merged, &landed) {
        (Some(number), Some(oid)) => Some(format!("PR #{number} merged as {oid}")),
        _ => trace_arg,
    };

    let has_trace = trace_arg.is_some() || seen.trace.as_deref().is_some_and(|t| !t.is_empty());
    if agent && !has_trace {
        return Err(MedhaError::Verification(format!(
            "{slug} has no **Trace:**, so there is nothing to close on"
        )));
    }

    if agent
        && !args.force
        && landed.is_none()
        && let Some(run) = seen.run.as_deref()
    {
        match outcome_of(run) {
            Some(word @ ("failed" | "budget-stop" | "aborted")) => {
                return Err(MedhaError::Refusal(format!(
                    "refusing: the verdict does not match the head ({slug} is [{word}]; --force closes it anyway)"
                )));
            }
            Some("passed") => {
                if let (Some(sha), Some(repo)) = (sha_of(run), note_repo(project_dir, &doc, env))
                    && verdict_is_stale(&repo, sha, seen.trace.as_deref().unwrap_or(""))
                {
                    return Err(MedhaError::Refusal(format!(
                        "refusing: the verdict does not match the head ({slug} is [stale]: verified at {sha}; verify again, or --force)"
                    )));
                }
            }
            _ => {}
        }
    }

    let lesson = match lesson_arg {
        Some(text) if normalize_words(&text).is_empty() => {
            return Err(MedhaError::Lesson(
                "the lesson is blank: say what you would want to know next time".to_owned(),
            ));
        }
        Some(text) => Some(text),
        None if agent => {
            return Err(MedhaError::Lesson(
                "closing a task needs a lesson: --lesson \"<what you would want to know next time>\""
                    .to_owned(),
            ));
        }
        None => None,
    };
    if let Some(text) = &lesson
        && normalize_words(text) == normalize_words(&seen.title)
    {
        return Err(MedhaError::Lesson(format!(
            "the lesson restates the title of {slug}: say what you would want to know next time"
        )));
    }

    if let Some(text) = &lesson {
        let day = clock.now().format("%Y-%m-%d");
        let entry = format!("- {day} · `{slug}` · {}\n", safe_text(text));
        append_lessons(project_dir, &entry)?;
    }

    doc.set_status(slug, "done")?;
    if let Some(run) = &run_arg {
        doc.upsert_last_block(slug, BlockKind::Run, &safe_text(run))?;
    }
    end_open_run(&mut doc, slug, &now)?;
    if landed.is_some() {
        merged::mark_run(&mut doc, slug, &now)?;
    }
    if let Some(trace) = &trace_arg {
        let trace = safe_text(trace);
        let current = block_of(doc.require_task(slug)?, &BlockKind::Trace).to_owned();
        let new = normalize_words(&trace);
        let value = if current.is_empty() {
            trace
        } else if new.is_empty() || normalize_words(&current).contains(&new) {
            current
        } else {
            format!("{current} · {trace}")
        };
        doc.upsert_block(slug, BlockKind::Trace, &value)?;
    }
    if lesson.is_some() {
        let link = format!("[[notes/lessons#{slug}]]");
        let current = doc
            .require_task(slug)?
            .block(&BlockKind::Trace)
            .map(|block| block.value.clone());
        if let Some(current) = current
            && !current.contains(&link)
        {
            let updated = format!("{current} · lesson: {link}");
            doc.upsert_block(slug, BlockKind::Trace, &updated)?;
        }
    }
    if let Some(note) = &note_arg {
        doc.append_block(slug, BlockKind::Note, &safe_text(note))?;
    }
    commit(file, doc.render_bytes(), Some(&before))?;

    let mut stderr = String::new();
    let month = now.get(..7).unwrap_or(&now);
    let line = format!("- {now} · done · {slug}");
    let log_written = match append_event_locked(project_dir, month, &line) {
        Ok(_) => true,
        Err(_) => {
            if !cli.json {
                stderr.push_str(&format!(
                    "medha: warning: {slug} is done but was not logged\n"
                ));
            }
            false
        }
    };
    let human = match args.merged {
        Some(number) => format!("{slug}: done (PR #{number} merged, receipt none)"),
        None => format!("{slug}: done"),
    };
    Ok(report(human, true, lesson.is_some(), log_written, stderr))
}
