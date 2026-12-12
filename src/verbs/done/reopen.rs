use crate::cli::Cli;
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::text_safety::safe_text;
use crate::verbs::log::{Prepared, append_event_locked, prepare_event};
use crate::verbs::{Target, VerbOutput, commit, project_name, read_snapshot, stamp};

use super::{Report, snapshot};

pub(super) fn reopen_task(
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
    let note = format!("Reopened: {}", safe_text(reason));

    let already = seen.status == "in-progress"
        && doc
            .require_task(slug)?
            .blocks_of(&BlockKind::Note)
            .any(|block| block.value == note);
    let report = |human: String, changed, log_written, stderr| {
        Report {
            cli,
            target,
            project: project.clone(),
            status: "in-progress",
            human,
            changed,
            lesson_recorded: false,
            log_written,
            stderr,
        }
        .finish()
    };
    if already {
        return Ok(report(
            format!("{slug}: already reopened"),
            false,
            false,
            String::new(),
        ));
    }
    if seen.owner != "agent" || seen.status != "review" {
        return Err(MedhaError::Contract(format!(
            "{slug} cannot be reopened: it must be an agent task in review (owner {}, status {})",
            seen.owner, seen.status
        )));
    }

    doc.set_status(slug, "in-progress")?;
    doc.append_block(slug, BlockKind::Note, &note)?;
    commit(file, doc.render_bytes(), Some(&before))?;

    let mut stderr = String::new();
    let month = now.get(..7).unwrap_or(&now);
    let log_written = match prepare_event(&now, "reopened", slug, Some(reason)) {
        Prepared::Refused { offending } => {
            if !cli.json {
                stderr.push_str(&format!(
                    "medha: warning: not logged: text names a credential ({offending}); \
                     refusing to record \"reopened · {slug}\", nothing appended\n"
                ));
            }
            false
        }
        Prepared::Line { line, .. } => match append_event_locked(project_dir, month, &line) {
            Ok(_) => true,
            Err(_) => {
                if !cli.json {
                    stderr.push_str(&format!(
                        "medha: warning: {slug} was reopened but not logged\n"
                    ));
                }
                false
            }
        },
    };
    Ok(report(
        format!("{slug}: in-progress (reopened)"),
        true,
        log_written,
        stderr,
    ))
}
