use std::ffi::OsString;
use std::io::Read;

use serde_json::json;

use crate::cli::{Cli, NoteArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::lock::{self, LockOptions};
use crate::secrets;
use crate::text_safety::safe_text;
use crate::verbs::{
    VerbOutput, block_of, collapse, commit, dir_of, find_project_in_vault, io_failure,
    is_kebab_slug, json_pretty, project_name, read_snapshot, stamp,
};

fn safe_body(body: &str) -> String {
    let mut fenced = false;
    body.split('\n')
        .map(|line| {
            let fence = line.trim_start().starts_with("```");
            let keep = fenced || fence;
            fenced ^= fence;
            if keep {
                line.to_owned()
            } else {
                safe_text(line)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn read_body(args: &NoteArgs) -> Result<String, MedhaError> {
    let raw = if let Some(body) = &args.body {
        body.clone()
    } else if let Some(path) = &args.body_file {
        std::fs::read_to_string(path).map_err(|err| io_failure(path, &err))?
    } else if args.stdin {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|err| MedhaError::Failure(format!("stdin: {err}")))?;
        text
    } else {
        String::new()
    };
    Ok(raw.trim_end_matches(['\r', '\n']).replace("\r\n", "\n"))
}

fn spelled_out(topic: &str) -> String {
    let words = topic.replace('-', " ");
    let mut chars = words.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn dominant_eol(bytes: &[u8]) -> &'static str {
    let text = String::from_utf8_lossy(bytes);
    let crlf = text.matches("\r\n").count();
    if crlf * 2 > text.matches('\n').count() {
        "\r\n"
    } else {
        "\n"
    }
}

pub fn run(
    cli: &Cli,
    args: &NoteArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    write(cli, args, clock, env, false)
}

pub(super) fn write(
    cli: &Cli,
    args: &NoteArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
    digest: bool,
) -> Result<VerbOutput, MedhaError> {
    let topic = &args.topic;
    if !is_kebab_slug(topic) {
        return Err(MedhaError::Usage(format!(
            "topic '{topic}' is not kebab-case (pattern: ^[a-z0-9]+(-[a-z0-9]+)*$)"
        )));
    }
    if let Some(task) = &args.link_task
        && !is_kebab_slug(task)
    {
        return Err(MedhaError::Usage(format!(
            "--link-task: '{task}' is not kebab-case"
        )));
    }
    let title = collapse(args.title.as_deref().unwrap_or(&spelled_out(topic)));
    let heading = collapse(args.heading.as_deref().unwrap_or("Update"));
    let raw_body = read_body(args)?;
    for text in [&title, &heading, &raw_body] {
        if let Some(offending) = secrets::check_refusal(text) {
            return Err(MedhaError::Contract(format!(
                "text names a credential ({offending}); nothing written"
            )));
        }
    }
    let (body, redacted) = secrets::redact_block(&safe_body(&raw_body));
    let title = safe_text(&title);
    let heading = safe_text(&heading);

    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let file = find_project_in_vault(&vault, &args.project)?;
    let project_dir = dir_of(&file);
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let options = if digest {
        options.for_run_finish()
    } else {
        options
    };
    let _guard = lock::acquire(&project_dir, &options, env, digest)?;

    let project_before = read_snapshot(&file)?;
    let mut project_doc = Document::from_bytes(&project_before)?;
    let project = project_name(&project_doc, &project_dir);
    let link = format!("[[notes/{topic}]]");
    let linked = match &args.link_task {
        Some(slug) => {
            let task = project_doc
                .find_task(slug)?
                .ok_or_else(|| MedhaError::Conflict(format!("task not found: {slug}")))?;
            let trace = block_of(task, &BlockKind::Trace).to_owned();
            if !trace.contains(&link) {
                let value = if trace.is_empty() {
                    link.clone()
                } else {
                    format!("{trace} · {link}")
                };
                project_doc.upsert_block(slug, BlockKind::Trace, &value)?;
            }
            true
        }
        None => false,
    };

    let notes = project_dir.join("notes");
    let path = notes.join(format!("{topic}.md"));
    let before = path.exists().then(|| read_snapshot(&path)).transpose()?;
    let prior = before.as_ref().filter(|bytes| {
        let marker = body.lines().next().unwrap_or_default();
        !digest || !bytes.starts_with(format!("# {title}\n\n{marker}\n").as_bytes())
    });
    let appended = match prior {
        Some(_) if !args.append => {
            return Err(MedhaError::Contract(format!(
                "note already exists: {}; pass --append to add a dated section",
                path.display()
            )));
        }
        Some(_) if body.is_empty() => {
            return Err(MedhaError::Usage(
                "--append needs a body (--body, --body-file or --stdin)".to_owned(),
            ));
        }
        Some(_) => true,
        None => false,
    };

    let after = match prior {
        Some(bytes) => {
            let eol = dominant_eol(bytes);
            let gap = if bytes.ends_with(b"\n") { "" } else { eol };
            let date = stamp(clock);
            let section = format!(
                "\n## {heading} ({})\n\n{body}\n",
                date.get(..10).unwrap_or(&date)
            );
            let mut out = bytes.clone();
            out.extend_from_slice(gap.as_bytes());
            out.extend_from_slice(section.replace('\n', eol).as_bytes());
            out
        }
        None if body.is_empty() => format!("# {title}\n").into_bytes(),
        None => format!("# {title}\n\n{body}\n").into_bytes(),
    };
    std::fs::create_dir_all(&notes).map_err(|err| io_failure(&notes, &err))?;
    commit(&path, &after, before.as_deref())?;
    if linked {
        commit(&file, project_doc.render_bytes(), Some(&project_before))?;
    }

    let mut stderr = String::new();
    if redacted && !cli.json {
        stderr.push_str(&format!(
            "medha: warning: redacted a secret in the text of note \"{topic}\"\n"
        ));
    }
    let stdout = if cli.json && !digest {
        json_pretty(&json!({
            "action": if appended { "appended" } else { "created" },
            "linked_task": args.link_task,
            "path": path.display().to_string(),
            "project": project,
            "redacted": redacted,
            "topic": topic,
        }))
    } else if appended {
        format!("{} (appended)\n", path.display())
    } else {
        format!("{}\n", path.display())
    };
    Ok(VerbOutput::new(stdout, stderr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fences_are_left_alone_and_the_rest_is_made_safe() {
        assert_eq!(
            safe_body("use <branch-name>\n```\n<raw>\n```\nthen <x>"),
            "use `<branch-name>`\n```\n<raw>\n```\nthen `<x>`"
        );
    }

    #[test]
    fn topic_is_spelled_out_and_eol_detected() {
        assert_eq!(spelled_out("lock-namespacing"), "Lock namespacing");
        assert_eq!(dominant_eol(b"a\r\nb\r\n"), "\r\n");
        assert_eq!(dominant_eol(b"a\nb\r\n"), "\n");
    }
}
