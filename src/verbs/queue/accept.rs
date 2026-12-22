use std::path::Path;

use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::text_safety::safe_text;
use crate::verbs::done::{append_lessons, end_open_run, normalize_words};
use crate::verbs::log::append_event_locked;
use crate::verbs::{
    VerbOutput, block_of, commit, dir_of, find_project_in_vault, git_output, read_snapshot, stamp,
};

use super::checks::git_here;
use super::evidence::classify;
use super::loading::{open_rows, repo_of, row_of};
use super::model::{Ctx, Say};
use super::prs::Prs;
use super::reconcile::{permits_close, reconcile_review, reviews};

pub(super) fn accept(
    ctx: &Ctx,
    project: &str,
    force: bool,
    only_merged: bool,
    slugs: &[String],
    lesson: &str,
) -> Result<VerbOutput, MedhaError> {
    let file = find_project_in_vault(&ctx.vault, project)?;
    let dir = dir_of(&file);
    let options = LockOptions::from_env(ctx.env, ctx.cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&dir, &options, ctx.env)?;
    let before = read_snapshot(&file)?;
    let mut doc = Document::from_bytes(&before)?;
    let repo = repo_of(&file, &doc, ctx.env);
    let now = stamp(ctx.clock);
    let mut say = Say {
        gate: Some((dir.clone(), now.clone())),
        ..Say::default()
    };
    let mut closing: Vec<(&str, String)> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    let mut prs = Prs::default();
    let auto_close = ctx.from_run
        && Document::read_file(&dir.join("loop.md")).is_ok_and(|doc| permits_close(&doc));
    for slug in slugs.iter().map(String::as_str) {
        if seen.contains(&slug) {
            continue;
        }
        seen.push(slug);
        let Some(task) = doc.find_task(slug)? else {
            say.refuse(3, slug, &format!("{slug} not found in {project}"));
            continue;
        };
        if ctx.from_run {
            if let Some(title) = reconcile_review(repo.as_deref(), &mut doc, slug, &mut say.out)? {
                if auto_close {
                    closing.push((slug, title));
                } else {
                    say.out.push_str(&format!(
                        "{slug}: would close ({title}); set close: merged in loop.md\n"
                    ));
                }
            }
            continue;
        }
        match task.status() {
            Some("done") => {
                say.out.push_str(&format!("{slug}: already done\n"));
                continue;
            }
            Some("review") => {}
            Some("in-progress" | "blocked") if only_merged => {}
            _ => {
                say.refuse(4, slug, &format!("{slug} is not in review"));
                continue;
            }
        }
        let Some(row) = row_of(task) else {
            continue;
        };
        if !row.has_trace {
            say.refuse(
                5,
                slug,
                &format!("{slug} has no **Trace:**, so there is nothing to close on"),
            );
            continue;
        }
        let class = classify(repo.as_deref(), &row, &mut prs);
        if only_merged && class.name != Some("merged") {
            let why = if class.tried.is_empty() {
                "cannot be proven an ancestor of origin/main".to_owned()
            } else {
                class.tried.clone()
            };
            say.refuse(6, slug, &format!("refusing: {slug} did not land: {why}"));
            continue;
        }
        if !force {
            if let Some(word @ ("failed" | "budget-stop" | "aborted")) = row.outcome {
                say.refuse(
                    6,
                    slug,
                    &format!(
                        "refusing: the verdict does not match the head ({slug} is [{word}]; --force closes it anyway)"
                    ),
                );
                continue;
            }
            if class.stale {
                say.refuse(
                    6,
                    slug,
                    &format!(
                        "refusing: the verdict does not match the head ({slug} is [stale]: verified at {}; verify again, or --force)",
                        row.sha
                    ),
                );
                continue;
            }
        }
        if !lesson.is_empty() && normalize_words(lesson) == normalize_words(&row.title) {
            say.refuse(
                9,
                slug,
                &format!(
                    "the lesson restates the title of {slug}: say what you would want to know next time"
                ),
            );
            continue;
        }
        let text = if normalize_words(lesson).is_empty() && class.name == Some("merged") {
            row.trace
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .chars()
                .take(200)
                .collect()
        } else {
            lesson.to_owned()
        };
        closing.push((slug, text));
    }
    if closing
        .iter()
        .any(|(_, text)| normalize_words(text).is_empty())
    {
        say.refuse(
            9,
            "",
            "closing a task needs a lesson: --lesson \"<what you would want to know next time>\"",
        );
        closing.clear();
    }
    if closing.is_empty() {
        if ctx.from_run && doc.render_bytes() != before {
            commit(&file, doc.render_bytes(), Some(&before))?;
        }
        return Ok(say.finish());
    }

    let day = ctx.clock.now().format("%Y-%m-%d");
    let entries: String = closing
        .iter()
        .map(|(slug, text)| format!("- {day} · `{slug}` · {}\n", safe_text(text)))
        .collect();
    append_lessons(&dir, &entries)?;
    let closing: Vec<&str> = closing.into_iter().map(|(slug, _)| slug).collect();
    for slug in &closing {
        doc.set_status(slug, "done")?;
        end_open_run(&mut doc, slug, &now)?;
        let link = format!("[[notes/lessons#{slug}]]");
        let current = block_of(doc.require_task(slug)?, &BlockKind::Trace).to_owned();
        if !current.contains(&link) {
            doc.upsert_block(
                slug,
                BlockKind::Trace,
                &format!("{current} · lesson: {link}"),
            )?;
        }
    }
    commit(&file, doc.render_bytes(), Some(&before))?;
    let month = now.get(..7).unwrap_or(&now);
    for slug in &closing {
        say.out.push_str(&format!("{slug}: done\n"));
        if append_event_locked(&dir, month, &format!("- {now} · done · {slug}")).is_err() {
            say.err.push_str(&format!(
                "medha: warning: {slug} is done but was not logged\n"
            ));
        }
    }
    Ok(say.finish())
}

pub(super) fn fetch_origin(repo: &Path) -> Result<String, String> {
    if git_output(repo, &["remote", "get-url", "origin"]).is_none() {
        return Ok("origin names no remote, so nothing was fetched".to_owned());
    }
    git_here(repo, &["fetch", "-q", "origin"])?;
    Ok("after git fetch -q origin".to_owned())
}

pub(super) fn accept_merged(
    ctx: &Ctx,
    project: &str,
    yes: bool,
    lesson: &str,
) -> Result<VerbOutput, MedhaError> {
    let file = find_project_in_vault(&ctx.vault, project)?;
    let doc = Document::from_bytes(&read_snapshot(&file)?)?;
    let candidates = ctx.from_run.then(|| reviews(&doc));
    if candidates.as_ref().is_some_and(Vec::is_empty) {
        return Ok(VerbOutput::default());
    }
    let Some(repo) = repo_of(&file, &doc, ctx.env) else {
        return Ok(VerbOutput {
            stderr: format!(
                "medha: the repository of {project} is not on this machine, so nothing can be proven merged\n"
            ),
            exit_code: 1,
            ..VerbOutput::default()
        });
    };
    let fetched = match fetch_origin(&repo) {
        Ok(note) => note,
        Err(why) => {
            return Ok(VerbOutput {
                stderr: format!(
                    "medha: cannot fetch origin of {}: {why}; a verdict on stale refs is worse than none\n",
                    repo.display()
                ),
                exit_code: 3,
                ..VerbOutput::default()
            });
        }
    };
    if let Some(slugs) = candidates {
        return accept(ctx, project, false, true, &slugs, lesson);
    }
    let mut prs = Prs::default();
    let mut say = Say::default();
    let mut merged: Vec<(String, String)> = Vec::new();
    for row in open_rows(&doc) {
        let class = classify(Some(&repo), &row, &mut prs);
        if class.name == Some("merged") {
            merged.push((row.slug, class.proof));
        } else if !class.proof.is_empty() && row.outcome.is_none() {
            say.out.push_str(&format!(
                "{}: on origin/main ({}) but has no passing receipt; not closed\n",
                row.slug, class.proof
            ));
        } else if class.proof.is_empty() && class.refuted {
            say.refuse(
                9,
                &row.slug,
                &format!(
                    "refusing: {} cites {}, and nothing proves it landed: {} · {fetched}",
                    row.slug, class.cited, class.tried
                ),
            );
        }
    }
    if merged.is_empty() {
        say.out
            .push_str(&format!("nothing open in {project} is on origin/main\n"));
        let mut out = say.finish();
        if out.exit_code == 0 {
            out.exit_code = 1;
        }
        return Ok(out);
    }
    if !yes {
        let mut out = format!(
            "{project}: {} task(s) in review are already on origin/main\n",
            merged.len()
        );
        for (slug, proof) in &merged {
            out.push_str(&format!("  {slug} · {proof}\n"));
        }
        out.push_str("nothing written; run again with --yes to close them\n");
        say.out = out;
        return Ok(say.finish());
    }
    let slugs: Vec<String> = merged.into_iter().map(|(slug, _)| slug).collect();
    let closed = accept(ctx, project, false, true, &slugs, lesson)?;
    say.out.push_str(&closed.stdout);
    say.err.push_str(&closed.stderr);
    say.worst = say.worst.max(closed.exit_code);
    Ok(say.finish())
}
