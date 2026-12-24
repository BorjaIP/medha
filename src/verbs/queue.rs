use std::ffi::OsString;

use crate::cli::{Cli, QueueArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::text_safety::safe_text;
use crate::verbs::{
    VerbOutput, block_of, commit, dir_of, find_project_in_vault, one_line, read_snapshot,
};

mod accept;
mod behind;
mod checks;
mod digest;
mod evidence;
mod land;
mod list;
mod loading;
mod model;
mod prs;
mod reconcile;
mod weekly;

use accept::{accept, accept_merged};
use digest::digest;
use land::land;
use list::list;
use model::Ctx;
pub(crate) use prs::{PrState, gh_pr, prs_of};
pub(crate) use reconcile::{landed_pr, reconcile};

fn back(ctx: &Ctx, project: &str, slug: &str, reason: &str) -> Result<VerbOutput, MedhaError> {
    let file = find_project_in_vault(&ctx.vault, project)?;
    let options = LockOptions::from_env(ctx.env, ctx.cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&dir_of(&file), &options, ctx.env)?;
    let before = read_snapshot(&file)?;
    let mut doc = Document::from_bytes(&before)?;
    let task = doc
        .find_task(slug)?
        .filter(|task| task.status() == Some("review"))
        .ok_or_else(|| MedhaError::Contract(format!("{slug} is not in review")))?;
    let attempt = task.blocks_of(&BlockKind::Run).count().max(1);
    let proposed = block_of(task, &BlockKind::Trace)
        .split(" · ")
        .next()
        .filter(|first| !first.is_empty() && !first.contains('!'))
        .unwrap_or("no trace yet");
    let entry = safe_text(&format!("{attempt} · {proposed} · {reason}"));
    let known = task
        .blocks_of(&BlockKind::Rejected)
        .any(|block| block.value == entry);
    let run = task
        .block(&BlockKind::Run)
        .map(|block| format!("{} · back: {reason}", block.value));
    doc.set_status(slug, "in-progress")?;
    let mut human = format!("{slug}: back to in-progress ({reason})");
    if known {
        human.push_str(" · already in the rejected list");
    } else {
        doc.append_block(slug, BlockKind::Rejected, &entry)?;
        if let Some(run) = run {
            doc.upsert_block(slug, BlockKind::Run, &safe_text(&run))?;
        }
    }
    commit(&file, doc.render_bytes(), Some(&before))?;
    Ok(VerbOutput::new(format!("{human}\n"), String::new()))
}

fn usage(text: &str) -> MedhaError {
    MedhaError::Usage(format!("usage: medha queue {text}"))
}

pub fn run(
    cli: &Cli,
    args: &QueueArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let closing = args.accept || args.accept_merged || args.land;
    if (args.force && !args.accept)
        || ((args.yes || args.dry_run) && !args.accept_merged)
        || (args.lesson.is_some() && !closing)
    {
        return Err(usage(
            "[--accept [--force] | --accept-merged [--yes] [--dry-run] | --land] [--lesson TEXT] ...",
        ));
    }
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let ctx = Ctx {
        cli,
        vault,
        env,
        clock,
        wait: args.poll_seconds,
        from_run: false,
    };
    let lesson = args
        .lesson
        .as_deref()
        .map(|text| one_line(text, true))
        .unwrap_or_default();
    let rest = args.args.as_slice();
    let first = rest.first().map(String::as_str);
    if args.accept {
        match rest {
            [project, slugs @ ..] if !slugs.is_empty() => {
                accept(&ctx, project, args.force, false, slugs, &lesson)
            }
            _ => Err(usage(
                "--accept <project> <slug>... --lesson TEXT [--force]",
            )),
        }
    } else if args.accept_merged {
        match rest {
            [project] => accept_merged(&ctx, project, args.yes && !args.dry_run, &lesson),
            _ => Err(usage("--accept-merged <project> [--yes] [--dry-run]")),
        }
    } else if args.land {
        match rest {
            [project, slugs @ ..] => land(&ctx, project, slugs, &lesson),
            _ => Err(usage("--land <project> [<slug>...] --lesson TEXT")),
        }
    } else if args.back {
        match rest {
            [project, slug, reason] => {
                let reason = one_line(reason, true);
                if reason.is_empty() {
                    return Err(usage(
                        "--back <project> <slug> <reason>: the reason is blank",
                    ));
                }
                back(&ctx, project, slug, &reason)
            }
            _ => Err(usage("--back <project> <slug> <reason>")),
        }
    } else if rest.len() > 1 {
        Err(usage(
            "[<project>] | --digest [<project>] | --weekly [<project>]",
        ))
    } else if args.digest {
        digest(&ctx, first)
    } else if args.weekly {
        weekly::run(&ctx, first)
    } else {
        list(&ctx, first)
    }
}
