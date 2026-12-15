use std::ffi::OsString;
use std::path::Path;

use crate::cli::{Cli, LintArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, TaskBlock};
use crate::verbs::done::sha_of;
use crate::verbs::findings::prs_in_task;
use crate::verbs::queue::{PrState, gh_pr};
use crate::verbs::verify::checkout::receipt_on_branch;
use crate::verbs::verify::{contract, run_is_open};
use crate::verbs::{
    VerbOutput, block_of, dir_of, frontmatter_value, project_entries, resolve_repo_dir,
};

mod annotate;

pub(super) struct Finding {
    pub(super) subject: String,
    pub(super) what: String,
    pub(super) fix: Option<String>,
    pub(super) note: Option<(String, String)>,
}

impl Finding {
    fn line(&self) -> String {
        match &self.fix {
            Some(fix) => format!("{}: {}; run: {fix}\n", self.subject, self.what),
            None => format!("{}: {}\n", self.subject, self.what),
        }
    }
}

pub(super) fn run(
    cli: &Cli,
    args: &LintArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let projects = match args.project.as_deref() {
        Some(name) => {
            let file = config::project_file(&vault, name)?;
            if !file.is_file() {
                return Err(MedhaError::Usage(format!("no such project: {name}")));
            }
            vec![(name.to_owned(), file)]
        }
        None => project_entries(&vault)?,
    };
    let mut stdout = String::new();
    let mut found = false;
    for (name, file) in &projects {
        let (findings, annotated) = annotate::audit(cli, args, clock, env, name, file)?;
        found |= !findings.is_empty();
        stdout.extend(findings.iter().map(Finding::line));
        stdout.extend(
            annotated
                .iter()
                .map(|subject| format!("annotated {subject}\n")),
        );
    }
    Ok(VerbOutput {
        stdout,
        stderr: String::new(),
        exit_code: u8::from(found),
    })
}

pub(super) fn scan(
    name: &str,
    file: &Path,
    doc: &Document,
    date: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Vec<Finding> {
    let dir = dir_of(file);
    let project = |what: &str, fix: String| Finding {
        subject: name.to_owned(),
        what: what.to_owned(),
        fix: Some(fix),
        note: None,
    };
    let mut found = Vec::new();
    match std::fs::read_to_string(dir.join("verify.md")) {
        Ok(text) if contract::is_legacy(&text) => found.push(project(
            "verify.md approves its command by a declaration",
            format!("medha acceptance {name} --approve"),
        )),
        Ok(_) => {}
        Err(_) => found.push(project(
            "no verify.md",
            format!("medha acceptance {name} --propose, then medha acceptance {name} --approve"),
        )),
    }
    let repo = resolve_repo_dir(file, frontmatter_value(doc, "repo").unwrap_or(""), env);
    for task in doc.tasks() {
        found.extend(of_task(name, task, repo.as_deref(), date));
    }
    found
}

fn merged_prs(repo: &Path, task: &TaskBlock) -> Vec<(u64, String)> {
    prs_in_task(task)
        .into_iter()
        .filter_map(|number| match gh_pr(repo, number) {
            PrState::Merged {
                commit: Some(oid), ..
            } => Some((number, oid)),
            _ => None,
        })
        .collect()
}

fn of_task(name: &str, task: &TaskBlock, repo: Option<&Path>, date: &str) -> Vec<Finding> {
    let Some(slug) = task.slug() else {
        return Vec::new();
    };
    let subject = format!("{name}/{slug}");
    let say = |what: String, fix: Option<String>| Finding {
        subject: subject.clone(),
        what,
        fix,
        note: None,
    };
    let status = task.status().unwrap_or("");
    let run = task
        .last_block(&BlockKind::Run)
        .map(|block| block.value.as_str());
    let open = run.filter(|run| run_is_open(run));
    let mut found = Vec::new();

    let merged = repo
        .filter(|_| status == "blocked")
        .map(|repo| merged_prs(repo, task))
        .unwrap_or_default();
    for (number, _) in &merged {
        found.push(say(
            format!("blocked and PR #{number} is merged"),
            Some(format!(
                "medha done {slug} --project {name} --merged {number} --lesson \"<…>\""
            )),
        ));
    }
    if merged.is_empty() && open.is_some() && matches!(status, "backlog" | "blocked") {
        found.push(say(
            format!("{status} with an open Run"),
            Some(format!(
                "medha done {slug} --project {name} --release \"close the run an earlier release left open\""
            )),
        ));
    }
    if status == "done" && open.is_some_and(|run| run.contains("started ")) {
        found.push(say("legacy: no ended".to_owned(), None));
    }
    if let Some(why) = block_of(task, &BlockKind::Baseline).strip_prefix("skipped · ") {
        let why = why.split(" · ").next().unwrap_or(why);
        found.push(say(format!("baseline skipped ({why})"), None));
    }
    if let (Some(repo), Some(sha)) = (repo, run.and_then(sha_of))
        && let Err(err) = receipt_on_branch(task, repo, sha)
    {
        let own = format!("receipt sha {sha} is not this task's");
        let noted = task
            .blocks_of(&BlockKind::Note)
            .any(|note| note.value.contains(&own));
        if !noted {
            let landed = merged_prs(repo, task)
                .into_iter()
                .next()
                .map(|(number, oid)| format!("; landed as PR #{number} {oid}"))
                .unwrap_or_default();
            let what =
                err.to_string()
                    .replacen("refusing to review: the pass at", "the receipt sha", 1);
            found.push(Finding {
                note: Some((slug.to_owned(), format!("audit {date}: {own}{landed}"))),
                ..say(what, Some("medha lint --receipts --annotate".to_owned()))
            });
        }
    }
    found
}
