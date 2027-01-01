use std::ffi::OsString;
use std::path::Path;

use serde_json::json;

use crate::anti_vision::{self, Sentence};
use crate::cli::{Cli, ReviewArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::text_safety::safe_text;
use crate::verbs::done::{normalize_words, sha_of, verdict_is_stale};
use crate::verbs::start::questions;
use crate::verbs::verify::checkout::{checkout_of, receipt_on_branch};
use crate::verbs::verify::with_confidence;
use crate::verbs::{
    VerbOutput, block_of, commit, frontmatter_value, json_pretty, one_line, outcome_in,
    project_name, read_snapshot, record_gate_refusal, resolve_repo_dir, resolve_target, run_dir,
    stamp,
};

pub(crate) mod ci;
mod foreign;
mod taste;

pub use foreign::foreign_sha;

struct Refusal {
    err: MedhaError,
    body: String,
}

fn refuse(
    cli: &Cli,
    refusal: Refusal,
    vision: Option<&[Sentence]>,
) -> Result<VerbOutput, MedhaError> {
    if cli.json {
        return Err(refusal.err);
    }
    let quoted = vision.and_then(|vision| anti_vision::quote(vision, &refusal.err.to_string()));
    let mut body = refusal.body;
    if let Some(sentence) = quoted {
        body.push_str(&format!("anti-vision: {}\n", sentence.text));
    }
    Ok(VerbOutput {
        stdout: String::new(),
        stderr: body,
        exit_code: u8::try_from(refusal.err.code()).unwrap_or(1),
    })
}

fn recorded(project_dir: &Path, code: i32, slug: &str, now: &str) {
    if let Some(warning) = record_gate_refusal(project_dir, code, slug, now) {
        eprint!("{warning}");
    }
}

fn baseline_refusal(file: &Path, slug: &str, baseline: &str, run: Option<&str>) -> Option<Refusal> {
    if baseline.is_empty() {
        return Some(Refusal {
            err: MedhaError::Verification(format!("checks-fail-first: {slug} has no baseline")),
            body: format!(
                "checks-fail-first: {slug} has no baseline\n  \
                 medha start writes it before the work; for one already under way:\n  \
                 medha start {} {slug} --resume --no-baseline \"<reason>\"\n",
                file.display()
            ),
        });
    }
    if let Some(why) = baseline.strip_prefix("skipped · ") {
        let why = why.split(" · ").next().unwrap_or(why);
        return Some(Refusal {
            err: MedhaError::Verification(format!(
                "checks-fail-first: {slug}'s baseline was skipped ({why})"
            )),
            body: format!(
                "checks-fail-first: {slug}'s baseline was skipped ({why}): that is a tool failure, not a decision\n  \
                 fix it and start again with --resume, or a person waives it:\n  \
                 medha start {} {slug} --resume --no-baseline \"<reason>\"\n",
                file.display()
            ),
        });
    }
    let base_sha = baseline
        .strip_prefix("red · ")
        .and_then(|rest| rest.split(" · ").nth(1))?;
    if base_sha == "no-git" {
        return None;
    }
    let pass = run.and_then(sha_of);
    if pass.is_some_and(|sha| !sha.starts_with(base_sha) && !base_sha.starts_with(sha)) {
        return None;
    }
    let said = pass.unwrap_or("with no sha").to_owned();
    Some(Refusal {
        err: MedhaError::Refusal(format!(
            "checks-fail-first: {slug} was red at {base_sha} and its pass is stamped {said}"
        )),
        body: format!(
            "checks-fail-first: {slug} was red at {base_sha} and its pass is stamped {said}\n  \
             commit the work, then run medha verify {} {slug} again\n",
            file.display()
        ),
    })
}

pub fn run(
    cli: &Cli,
    args: &ReviewArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let trace = args
        .trace
        .as_ref()
        .map(|text| one_line(text, false))
        .filter(|text| !text.is_empty());
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(project_dir, &options, env)?;
    let now = stamp(clock);

    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let task = doc
        .find_task(slug)?
        .ok_or_else(|| MedhaError::Usage(format!("task not found: {slug}")))?;
    let status = task
        .status()
        .ok_or_else(|| MedhaError::Contract(format!("{slug} has no status:: field")))?;
    let run = task.last_block(&BlockKind::Run).map(|b| b.value.as_str());
    let baseline = block_of(task, &BlockKind::Baseline).to_owned();
    let seen_trace = block_of(task, &BlockKind::Trace).to_owned();
    let acceptance = block_of(task, &BlockKind::Acceptance).to_owned();
    let asked = questions::asked(task);
    let project = project_name(&doc, project_dir);
    let repo = frontmatter_value(&doc, "repo").and_then(|raw| resolve_repo_dir(file, raw, env));
    let vision = anti_vision::read(project_dir);

    if status != "in-progress" {
        return refuse(
            cli,
            Refusal {
                err: MedhaError::Contract(format!("'{slug}' is {status}, not in-progress")),
                body: format!("'{slug}' is {status}, not in-progress\n"),
            },
            vision.as_deref(),
        );
    }

    let ci = ci::prepare(project_dir, repo.as_deref(), task, trace.as_deref(), &now)?;
    let run = ci.as_deref().or(run);
    let receipt = run.and_then(outcome_in);
    if ci.is_none() && receipt != Some("passed") {
        let said = receipt.unwrap_or("nothing");
        recorded(project_dir, 6, slug, &now);
        return refuse(
            cli,
            Refusal {
                err: MedhaError::Refusal(format!(
                    "refusing to review '{slug}': the receipt says '{said}'"
                )),
                body: format!(
                    "refusing to review '{slug}': the receipt says '{said}'.\n  \
                     Run medha verify {} {slug} first; a review without a pass is a claim.\n",
                    file.display()
                ),
            },
            vision.as_deref(),
        );
    }

    if ci.is_none()
        && let Some(refusal) = baseline_refusal(file, slug, &baseline, run)
    {
        recorded(project_dir, refusal.err.code(), slug, &now);
        return refuse(cli, refusal, vision.as_deref());
    }

    let names_checkout = run.is_some_and(|run| run.contains("checkout:"));
    let judged_in = repo
        .or_else(|| names_checkout.then(|| run_dir(project_dir, &doc)))
        .map(|base| checkout_of(task, base, env))
        .transpose()?;
    if let (Some(sha), Some(dir)) = (run.and_then(sha_of), judged_in.as_deref())
        && verdict_is_stale(dir, sha, &seen_trace)
    {
        recorded(project_dir, 6, slug, &now);
        return refuse(
            cli,
            Refusal {
                err: MedhaError::Refusal(format!(
                    "refusing to review '{slug}': the pass at {sha} is stale"
                )),
                body: format!(
                    "refusing to review '{slug}': the pass at {sha} no longer matches the head of {}.\n  \
                     run medha verify {} {slug} again, then review it\n",
                    dir.display(),
                    file.display()
                ),
            },
            vision.as_deref(),
        );
    }

    let mut note = String::new();
    if let (Some(sha), Some(dir)) = (run.and_then(sha_of), judged_in.as_deref()) {
        match receipt_on_branch(doc.require_task(slug)?, dir, sha) {
            Ok(said) => note = said.unwrap_or_default(),
            Err(err) => {
                recorded(project_dir, 6, slug, &now);
                let body = format!(
                    "{err}\n  run medha verify {} {slug} on the task's branch, then review it\n",
                    file.display()
                );
                return refuse(cli, Refusal { err, body }, vision.as_deref());
            }
        }
    }

    if let (Some(sha), Some(dir)) = (run.and_then(sha_of), judged_in.as_deref())
        && let Some(why) = foreign_sha(dir, sha, &seen_trace)
    {
        recorded(project_dir, 6, slug, &now);
        return refuse(
            cli,
            Refusal {
                err: MedhaError::Refusal(format!("refusing to review '{slug}': {why}")),
                body: format!(
                    "refusing to review '{slug}': {why}\n  \
                     a receipt whose sha belongs to another pull request proves nothing about this one.\n  \
                     verify {} {slug} on its branch, then review it\n",
                    file.display()
                ),
            },
            vision.as_deref(),
        );
    }

    ci::stamp(&mut doc, slug, ci.as_deref())?;
    if let Some(trace) = &trace {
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
    // the trace is half of what the score reads, so the stamp waits until it is written
    let run_line = doc
        .require_task(slug)?
        .last_block(&BlockKind::Run)
        .map(|block| block.value.clone())
        .filter(|run| run.contains("confidence "));
    if let (Some(dir), Some(current)) = (judged_in.as_deref(), run_line) {
        let value = crate::score::of(dir, &current, doc.require_task(slug)?).value;
        doc.upsert_last_block(slug, BlockKind::Run, &with_confidence(&current, value))?;
    }
    commit(file, doc.render_bytes(), Some(&before))?;

    let stdout = if cli.json {
        let asked: Vec<_> = asked
            .iter()
            .map(|(question, answer)| json!({"answer": answer, "question": question}))
            .collect();
        let kept: Vec<&str> = vision
            .iter()
            .flatten()
            .map(|sentence| sentence.text.as_str())
            .collect();
        json_pretty(&json!({
            "acceptance": acceptance,
            "anti_vision": kept,
            "changed": true,
            "path": file.display().to_string(),
            "project": project,
            "questions": asked,
            "slug": slug,
            "status": "review",
        }))
    } else {
        let mut out = String::new();
        for sentence in vision.iter().flatten() {
            out.push_str(&format!("anti-vision: {}\n", sentence.text));
        }
        out.push_str(&taste::line(project_dir));
        out.push_str(&format!("{slug}: review\n"));
        if !asked.is_empty() {
            out.push_str(&format!("acceptance: {acceptance}\n"));
        }
        for (question, answer) in &asked {
            let answer = answer.as_deref().unwrap_or("unanswered");
            out.push_str(&format!("asked: {question}\n  answered: {answer}\n"));
        }
        out
    };
    Ok(VerbOutput::new(stdout, note))
}
