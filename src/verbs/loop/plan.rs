use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::cli::Cli;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock;
use crate::verbs::{self, block_of, commit, io_failure, read_snapshot};

use super::world::World;

fn refused(path: &Path, message: String) -> MedhaError {
    MedhaError::Refusal(format!("{}: {message}", path.display()))
}

fn check_slug(note: &Path, slug: &str) -> Result<(), MedhaError> {
    if !verbs::is_kebab_slug(slug) {
        return Err(MedhaError::Usage(format!(
            "slug must be kebab-case: {slug}"
        )));
    }
    let doc = Document::read_file(note)?;
    if doc.find_task(slug)?.is_none() {
        return Err(MedhaError::Failure(format!(
            "task {slug} not found in {}",
            note.display()
        )));
    }
    Ok(())
}

fn plan_path(dir: &Path, slug: &str) -> PathBuf {
    crate::paths::state_dir(dir)
        .join("plans")
        .join(format!("{slug}.md"))
}

fn stamp_of(doc: &Document, slug: &str) -> String {
    let Ok(task) = doc.require_task(slug) else {
        return String::new();
    };
    let Some(rest) = block_of(task, &BlockKind::Plan).strip_prefix("sha256:") else {
        return String::new();
    };
    rest.chars().take_while(|c| c.is_ascii_hexdigit()).collect()
}

fn proposal_range(text: &str) -> Option<(usize, usize)> {
    let mut offset = 0usize;
    let mut fence: Option<(char, usize)> = None;
    let mut from: Option<usize> = None;
    let mut to: Option<usize> = None;
    let mut count = 0usize;
    let mut inside = false;
    for part in text.split_inclusive('\n') {
        let line = part.strip_suffix('\n').unwrap_or(part);
        let body = line.strip_suffix('\r').unwrap_or(line);
        let mut probe = body;
        let mut stripped = 0;
        while stripped < 3 && probe.starts_with(' ') {
            probe = &probe[1..];
            stripped += 1;
        }
        let mark = probe.chars().next();
        let run = match mark {
            Some(mark @ ('`' | '~')) => probe.chars().take_while(|c| *c == mark).count(),
            _ => 0,
        };
        let rest = &probe[run.min(probe.len())..];
        if let Some((open, size)) = fence {
            if run >= size && mark == Some(open) && rest.trim().is_empty() {
                fence = None;
            }
        } else if run > 0 && !(mark == Some('`') && rest.contains('`')) {
            fence = mark.map(|mark| (mark, run));
        } else if body == "## Proposal" || body.trim_end_matches([' ', '\t']) == "## Proposal" {
            count += 1;
            from = Some(offset + line.len() + 1);
            inside = true;
        } else if inside
            && (body == "#" || body.starts_with("# ") || body == "##" || body.starts_with("## "))
        {
            to = Some(offset);
            inside = false;
        }
        offset += line.len() + 1;
    }
    if count != 1 {
        return None;
    }
    Some((from?, to.unwrap_or(text.len())))
}

pub(super) fn stamp(
    world: &World,
    slug: &str,
    cli: &Cli,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<String, MedhaError> {
    check_slug(&world.note, slug)?;
    let plan = plan_path(&world.dir, slug);
    if !plan.is_file() {
        return Err(refused(
            &world.note,
            format!("no plan to stamp: {}", plan.display()),
        ));
    }
    let options = world.options(cli, env)?;
    let guard = lock::acquire_with(&world.dir, &options, env)?;
    let text = std::fs::read_to_string(&plan).map_err(|err| io_failure(&plan, &err))?;
    let (from, to) = proposal_range(&text)
        .ok_or_else(|| refused(&plan, "needs exactly one '## Proposal' heading".to_owned()))?;
    let proposal = &text.as_bytes()[from..to];
    if !proposal.iter().any(|b| !b.is_ascii_whitespace()) {
        return Err(refused(
            &plan,
            "has nothing under '## Proposal' (use ### for its parts)".to_owned(),
        ));
    }
    let hash = lock::sha256_hex(proposal);
    let before = read_snapshot(&world.note)?;
    let mut doc = Document::from_bytes(&before)?;
    let entry = format!("sha256:{hash} · {now}");
    if doc.upsert_block(slug, BlockKind::Plan, &entry)? {
        commit(&world.note, doc.render_bytes(), Some(&before))?;
    }
    drop(guard);
    Ok(format!("{hash}\n"))
}

pub(super) fn verify(world: &World, slug: &str) -> Result<String, MedhaError> {
    check_slug(&world.note, slug)?;
    let plan = plan_path(&world.dir, slug);
    let doc = Document::read_file(&world.note)?;
    let stamped = stamp_of(&doc, slug);
    if stamped.len() != 64 {
        return Err(refused(
            &world.note,
            format!("{slug} has no plan stamp: nothing was approved"),
        ));
    }
    let short = &stamped[..7];
    if !plan.is_file() {
        return Err(refused(
            &world.note,
            format!(
                "plan changed after the stamp: {short} -> missing ({})",
                plan.display()
            ),
        ));
    }
    let text = std::fs::read_to_string(&plan).map_err(|err| io_failure(&plan, &err))?;
    let (from, to) = proposal_range(&text).ok_or_else(|| {
        refused(
            &world.note,
            format!(
                "plan changed after the stamp: {short} -> unreadable (not exactly one '## Proposal')"
            ),
        )
    })?;
    let hash = lock::sha256_hex(&text.as_bytes()[from..to]);
    if hash != stamped {
        return Err(refused(
            &world.note,
            format!("plan changed after the stamp: {short} -> {}", &hash[..7]),
        ));
    }
    Ok(format!("{hash}\n"))
}
