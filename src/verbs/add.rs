use std::ffi::OsString;

use serde_json::json;

use crate::budget::parse_budget;
use crate::cli::{AddArgs, Cli};
use crate::clock::Clock;
use crate::config;
use crate::discovered_limits::Limits;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, NewTask, checks};
use crate::lock::{self, LockOptions};
use crate::text_safety::safe_text;
use crate::verbs::log::{Prepared, append_event_locked, prepare_event};
use crate::verbs::{
    VerbOutput, block_of, collapse, commit, dir_of, field_of, find_project_in_vault, is_kebab_slug,
    json_pretty, project_name, read_snapshot, slugify, stamp,
};

mod discovered;
pub(super) use discovered::parts as origin_parts;

fn list_of(
    flag: &str,
    value: &str,
    expected: &str,
    valid: impl Fn(&str) -> bool,
) -> Result<(), MedhaError> {
    if value.split(',').all(valid) {
        Ok(())
    } else {
        Err(MedhaError::Usage(format!(
            "{flag}: expected {expected}, got '{value}'"
        )))
    }
}

pub fn run(
    cli: &Cli,
    args: &AddArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let raw_title = collapse(&args.title);
    if raw_title.is_empty() {
        return Err(MedhaError::Usage("title is required".to_owned()));
    }
    let slug = args.slug.clone().unwrap_or_else(|| slugify(&raw_title));
    if !is_kebab_slug(&slug) {
        return Err(MedhaError::Usage(format!(
            "slug '{slug}' is not kebab-case (pattern: ^[a-z0-9]+(-[a-z0-9]+)*$)"
        )));
    }
    if let Some(milestone) = &args.milestone
        && !is_kebab_slug(milestone)
    {
        return Err(MedhaError::Usage(format!(
            "--milestone: '{milestone}' is not kebab-case"
        )));
    }
    if let Some(blocked_by) = &args.blocked_by {
        list_of(
            "--blocked-by",
            blocked_by,
            "task slugs or external:<name>",
            |item| {
                item.strip_prefix("external:")
                    .map_or_else(|| is_kebab_slug(item), |name| !name.is_empty())
            },
        )?;
    }
    if let Some(touch) = &args.touch {
        list_of("--touch", touch, "comma-separated globs", |glob| {
            !glob.is_empty() && !glob.contains(char::is_whitespace)
        })?;
    }
    if let Some(budget) = &args.budget {
        parse_budget(budget).map_err(MedhaError::Contract)?;
    }
    if let Some(script) = &args.verify
        && !super::verify::valid_script(script)
    {
        return Err(MedhaError::Usage(
            "--verify: expected one script name (letters, digits and _ . / -)".to_owned(),
        ));
    }
    if let Some(source) = &args.discovered_by {
        if !is_kebab_slug(source) {
            return Err(MedhaError::Usage(format!(
                "--discovered-by: '{source}' is not a task slug"
            )));
        }
        discovered::refuse_high(&args.priority)?;
    }
    let check_lines: Vec<&str> = args.check.iter().map(String::as_str).collect();
    checks::parse_all(&check_lines).map_err(|why| MedhaError::Usage(format!("--check: {why}")))?;
    let title = safe_text(&raw_title);
    let text = |value: &Option<String>| {
        value
            .as_deref()
            .map(|text| safe_text(&collapse(text)))
            .filter(|text| !text.is_empty())
    };
    let mut blocks = vec![(BlockKind::Title, title.clone())];
    blocks.extend(text(&args.description).map(|d| (BlockKind::Description, d)));
    blocks.extend(text(&args.acceptance).map(|a| (BlockKind::Acceptance, a)));
    blocks.extend(
        check_lines
            .iter()
            .map(|line| (BlockKind::Check, checks::canonical_line(line))),
    );
    let extra_fields = [
        ("blocked_by", args.blocked_by.as_deref()),
        ("milestone", args.milestone.as_deref()),
        ("budget", args.budget.as_deref()),
        ("touch", args.touch.as_deref()),
        ("mode", args.goal.then_some("goal")),
        ("verify", args.verify.as_deref()),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|v| (key.to_owned(), v.to_owned())))
    .collect();

    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let file = find_project_in_vault(&vault, &args.project)?;
    let project_dir = dir_of(&file);
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&project_dir, &options, env)?;
    let limits = match &args.discovered_by {
        Some(_) => crate::verbs::r#loop::declared_discovered(&project_dir)?,
        None => Limits::default(),
    };
    let owner = match &args.discovered_by {
        Some(_) => discovered::owner(&limits.owner, args.owner.as_deref())?,
        None => args.owner.clone().unwrap_or_else(|| "agent".to_owned()),
    };

    let before = read_snapshot(&file)?;
    let mut doc = Document::from_bytes(&before)?;
    let project = project_name(&doc, &project_dir);
    let mut status = "backlog".to_owned();
    let created = match doc.find_task(&slug)? {
        Some(existing) if args.discovered_by.is_some() => {
            field_of(existing, "status").clone_into(&mut status);
            false
        }
        Some(existing) => {
            let same = args.if_absent
                && existing.status() != Some("done")
                && block_of(existing, &BlockKind::Title) == title
                && field_of(existing, "owner") == owner
                && field_of(existing, "priority") == args.priority
                && field_of(existing, "type") == args.task_type;
            if !same {
                return Err(MedhaError::Usage(format!(
                    "slug '{slug}' already exists in project '{project}'"
                )));
            }
            false
        }
        None => args.discovered_by.is_none() || !discovered::archived(&project_dir, &slug),
    };
    if !created && !check_lines.is_empty() {
        return Err(MedhaError::Conflict(
            crate::verbs::acceptance::checks::existing(&project, &slug, &status),
        ));
    }

    let mut stderr = String::new();
    let now = stamp(clock);
    if let Some(source) = &args.discovered_by {
        if created {
            let origin = discovered::origin(&doc, source, &now, env)?;
            discovered::refuse_capped(&doc, &origin, &limits, &project_dir, &slug, &now)?;
            blocks.push((BlockKind::Origin, origin));
        } else {
            let text = format!("discovered by {source}");
            if let Prepared::Line { line, .. } =
                prepare_event(&now, "seen again", &slug, Some(&text))
            {
                let month = now.get(..7).unwrap_or(&now);
                if append_event_locked(&project_dir, month, &line).is_err() && !cli.json {
                    stderr.push_str(&format!(
                        "medha: warning: {slug} was seen again but not logged\n"
                    ));
                }
            }
        }
    }
    if created {
        doc.insert_task(&NewTask {
            owner: owner.clone(),
            status: "backlog".to_owned(),
            priority: args.priority.clone(),
            task_type: args.task_type.clone(),
            slug: slug.clone(),
            extra_fields,
            blocks,
        })?;
        commit(&file, doc.render_bytes(), Some(&before))?;

        let kind = format!("{owner}/{}", args.task_type);
        let logged = match prepare_event(&now, "created", &slug, Some(&kind)) {
            Prepared::Line { line, .. } => {
                append_event_locked(&project_dir, now.get(..7).unwrap_or(&now), &line).is_ok()
            }
            Prepared::Refused { .. } => false,
        };
        if !logged && !cli.json {
            stderr.push_str(&format!(
                "medha: warning: {slug} was added but not logged\n"
            ));
        }
    }

    let stdout = if cli.json {
        json_pretty(&json!({
            "created": created,
            "owner": owner,
            "path": file.display().to_string(),
            "priority": args.priority,
            "project": project,
            "slug": slug,
            "status": status,
            "title": title,
            "type": args.task_type,
        }))
    } else {
        format!("{slug}\n")
    };
    Ok(VerbOutput::new(stdout, stderr))
}
