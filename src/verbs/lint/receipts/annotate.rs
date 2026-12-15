use std::ffi::OsString;
use std::path::Path;

use crate::cli::{Cli, LintArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::text_safety::safe_text;
use crate::verbs::log::{Prepared, append_event_locked, prepare_event};
use crate::verbs::{commit, dir_of, read_snapshot, stamp};

use super::{Finding, scan};

pub(super) fn audit(
    cli: &Cli,
    args: &LintArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
    name: &str,
    file: &Path,
) -> Result<(Vec<Finding>, Vec<String>), MedhaError> {
    let dir = dir_of(file);
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = args
        .annotate
        .then(|| lock::acquire_with(&dir, &options, env))
        .transpose()?;
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let now = stamp(clock);
    let found = scan(name, file, &doc, now.get(..10).unwrap_or(&now), env);
    let mut annotated = Vec::new();
    if args.annotate {
        let notes = found.iter().filter_map(|finding| finding.note.as_ref());
        for (slug, text) in notes {
            doc.append_block(slug, BlockKind::Note, &safe_text(text))?;
            annotated.push((slug.as_str(), text.as_str()));
        }
        if !annotated.is_empty() {
            commit(file, doc.render_bytes(), Some(&before))?;
        }
        let month = now.get(..7).unwrap_or(&now);
        for (slug, text) in &annotated {
            if let Prepared::Line { line, .. } = prepare_event(&now, "audited", slug, Some(text)) {
                append_event_locked(&dir, month, &line)?;
            }
        }
    }
    let subjects = annotated
        .iter()
        .map(|(slug, _)| format!("{name}/{slug}"))
        .collect();
    Ok((found, subjects))
}
