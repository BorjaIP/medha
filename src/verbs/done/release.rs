use crate::cli::Cli;
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::text_safety::safe_text;
use crate::verbs::log::{Prepared, append_event_locked, prepare_event};
use crate::verbs::verify::{run_is_open, with_ended};
use crate::verbs::{Target, VerbOutput, commit, project_name, read_snapshot, stamp};

use super::{Report, snapshot};

pub(super) fn release_task(
    cli: &Cli,
    target: &Target,
    reason: &str,
    clock: &dyn Clock,
) -> Result<VerbOutput, MedhaError> {
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let now = stamp(clock);
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let seen = snapshot(&doc, slug)?;
    let project = project_name(&doc, project_dir);
    let open_run = seen.run.as_deref().is_some_and(run_is_open);
    if !(matches!(seen.status.as_str(), "in-progress" | "blocked")
        || seen.status == "backlog" && open_run)
    {
        return Err(MedhaError::Contract(format!(
            "{slug} cannot be released: it is {}, not in-progress, blocked or backlog with an open run (a task in review goes back with --reopen)",
            seen.status
        )));
    }

    let note = format!("Released: {}", safe_text(reason));
    doc.set_status(slug, "backlog")?;
    let open_run = doc
        .require_task(slug)?
        .last_block(&BlockKind::Run)
        .map(|block| block.value.clone())
        .filter(|run| run_is_open(run));
    if let Some(run) = open_run {
        let closed = format!("{} · released", with_ended(&run, &now));
        doc.upsert_last_block(slug, BlockKind::Run, &closed)?;
    }
    doc.append_block(slug, BlockKind::Note, &note)?;
    commit(file, doc.render_bytes(), Some(&before))?;

    let mut stderr = String::new();
    let month = now.get(..7).unwrap_or(&now);
    let log_written = match prepare_event(&now, "released", slug, Some(reason)) {
        Prepared::Refused { offending } => {
            if !cli.json {
                stderr.push_str(&format!(
                    "medha: warning: not logged: text names a credential ({offending}); \
                     refusing to record \"released · {slug}\", nothing appended\n"
                ));
            }
            false
        }
        Prepared::Line { line, .. } => match append_event_locked(project_dir, month, &line) {
            Ok(_) => true,
            Err(_) => {
                if !cli.json {
                    stderr.push_str(&format!(
                        "medha: warning: {slug} was released but not logged\n"
                    ));
                }
                false
            }
        },
    };
    Ok(Report {
        cli,
        target,
        project,
        status: "backlog",
        human: format!("{slug}: backlog (released)"),
        changed: true,
        lesson_recorded: false,
        log_written,
        stderr,
    }
    .finish())
}
