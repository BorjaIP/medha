use std::ffi::OsString;

use super::BenchArgs;
use crate::cli::Cli;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, NewTask};
use crate::lock::{self, LockOptions};
use crate::verbs::{VerbOutput, commit, read_snapshot, resolve_target};

use super::part;

pub(super) fn kebab(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

pub(super) fn run(
    cli: &Cli,
    args: &BenchArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let slug = args.slug.as_deref().ok_or_else(|| {
        MedhaError::Usage(
            "bench clone needs a slug: medha bench clone <slug> --configs a,b --project <p>"
                .to_owned(),
        )
    })?;
    let configs: Vec<&str> = args
        .configs
        .as_deref()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|config| !config.is_empty())
        .collect();
    if configs.is_empty() {
        return Err(MedhaError::Usage(
            "bench clone needs --configs a,b".to_owned(),
        ));
    }
    let tag = args
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|tag| !tag.is_empty() && !tag.contains([' ', '\t', '\n', '\r', '·']))
        .ok_or_else(|| MedhaError::Usage("bench clone needs --tag <tag>".to_owned()))?;
    if args.runs == 0 {
        return Err(MedhaError::Usage("--runs must be at least 1".to_owned()));
    }
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [Some(slug), None],
        env,
    )?;
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&target.project_dir, &options, env)?;
    let before = read_snapshot(&target.file)?;
    let mut doc = Document::from_bytes(&before)?;
    let (title, description, acceptance, owner, priority, kind, base) = {
        let task = doc.require_task(slug)?;
        if task.status() != Some("done") {
            return Err(MedhaError::Contract(format!(
                "{slug} is not done; only a done task can be benched"
            )));
        }
        let acceptance = task
            .block(&BlockKind::Acceptance)
            .map(|block| block.value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                MedhaError::Contract(format!("{slug} has no **Acceptance:** to replay"))
            })?;
        let run = task
            .last_block(&BlockKind::Run)
            .map(|block| block.value.as_str())
            .ok_or_else(|| MedhaError::Contract(format!("{slug} has no **Run:** receipt")))?;
        if !run.contains("outcome ") {
            return Err(MedhaError::Contract(format!(
                "{slug} has no outcome in its **Run:** receipt"
            )));
        }
        let base = part(run, "base ")
            .map(str::trim)
            .filter(|base| !base.is_empty())
            .ok_or_else(|| {
                MedhaError::Contract(format!("{slug} has no `base <sha>` in its **Run:** line"))
            })?;
        if base.contains([' ', '\t', '\n', '\r', '·']) {
            return Err(MedhaError::Contract(format!(
                "{slug} has a base that is not one commit-ish: {base}"
            )));
        }
        let base = base.to_owned();
        let title = task
            .block(&BlockKind::Title)
            .map(|block| block.value.trim().to_owned())
            .unwrap_or_else(|| slug.to_owned());
        let description = task
            .block(&BlockKind::Description)
            .map(|block| block.value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let owner = task
            .field("owner")
            .map(|field| field.value.clone())
            .unwrap_or_else(|| "agent".to_owned());
        let priority = task
            .field("priority")
            .map(|field| field.value.clone())
            .unwrap_or_else(|| "medium".to_owned());
        let kind = task
            .field("type")
            .map(|field| field.value.clone())
            .unwrap_or_else(|| "chore".to_owned());
        (title, description, acceptance, owner, priority, kind, base)
    };
    let mut planned: Vec<(&str, String)> = Vec::new();
    for config in configs.iter().copied() {
        let Some(spec) = crate::harness::spec(config) else {
            return Err(MedhaError::Contract(format!(
                "--configs takes <type> or <type>:<model> with <type> one of {}: {config}",
                crate::harness::NAMES.join(" ")
            )));
        };
        let config_slug = kebab(spec);
        if config_slug.is_empty() {
            return Err(MedhaError::Usage(format!(
                "--configs entry has no kebab characters: {spec}"
            )));
        }
        if planned.iter().any(|(_, slug)| slug == &config_slug) {
            return Err(MedhaError::Usage(format!(
                "--configs entries collide on the slug {config_slug}: {spec}"
            )));
        }
        planned.push((spec, config_slug));
    }
    let mut written = Vec::new();
    for (config, config_slug) in planned {
        for run in 1..=args.runs {
            let trial = format!("{slug}-{config_slug}-{run}");
            if doc.find_task(&trial)?.is_some() {
                return Err(MedhaError::Contract(format!(
                    "trial {trial} already exists"
                )));
            }
            let mut blocks = vec![(BlockKind::Title, title.clone())];
            if let Some(description) = &description {
                blocks.push((BlockKind::Description, description.clone()));
            }
            blocks.push((BlockKind::Acceptance, acceptance.clone()));
            let mut extra_fields = vec![
                ("bench".to_owned(), tag.to_owned()),
                ("variant".to_owned(), config.to_owned()),
                ("base".to_owned(), base.clone()),
            ];
            if args.holdout {
                extra_fields.push(("holdout".to_owned(), "true".to_owned()));
            }
            doc.insert_task(&NewTask {
                owner: owner.clone(),
                status: "backlog".to_owned(),
                priority: priority.clone(),
                task_type: kind.clone(),
                slug: trial.clone(),
                extra_fields,
                blocks,
            })?;
            written.push(trial);
        }
    }
    commit(&target.file, doc.render_bytes(), Some(&before))?;
    let stdout = if cli.json {
        crate::verbs::json_pretty(&serde_json::json!({ "written": written }))
    } else {
        format!("{}\n", written.join("\n"))
    };
    Ok(VerbOutput::new(stdout, String::new()))
}
