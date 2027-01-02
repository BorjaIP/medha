use std::collections::HashSet;
use std::path::Path;

use super::stacks::{self, Proposal};

const JOBS: [&str; 7] = ["test", "tests", "suite", "ci", "lint", "check", "rust"];
const SETUP: [&str; 5] = ["rustup", "apt-get", "sudo", "mkdir", "corepack"];
const MANAGERS: [&str; 12] = [
    "npm", "yarn", "pnpm", "bun", "pip", "pip3", "poetry", "uv", "cargo", "go", "gem", "composer",
];

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn kebab(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

fn is_setup(command: &str) -> bool {
    let mut words = command.split_whitespace();
    let Some(first) = words.next() else {
        return true;
    };
    if SETUP.contains(&first) {
        return true;
    }
    MANAGERS.contains(&first)
        && words
            .next()
            .is_some_and(|verb| verb == "install" || verb == "ci")
}

fn strip_quotes(value: &str) -> String {
    value
        .trim()
        .trim_matches(|c| c == '\'' || c == '"')
        .to_owned()
}

fn step_parts(block: &[&str]) -> Option<(Option<String>, String)> {
    let key_indent = indent_of(block.first()?) + 2;
    let (mut name, mut run, mut at) = (None, None, 0);
    while at < block.len() {
        let line = block[at];
        let trimmed = line.trim_start();
        let indent = indent_of(line);
        let current = if at == 0 { indent + 2 } else { indent };
        let printed = if at == 0 {
            trimmed.strip_prefix("- ").unwrap_or(trimmed)
        } else {
            trimmed
        };
        if current == key_indent
            && let Some((key, value)) = printed.split_once(':')
        {
            match key.trim() {
                "name" => name = Some(strip_quotes(value)),
                "run" => {
                    let value = value.trim();
                    if value.starts_with('|') || value.starts_with('>') {
                        let mut parts = Vec::new();
                        at += 1;
                        while at < block.len()
                            && (block[at].trim().is_empty() || indent_of(block[at]) > key_indent)
                        {
                            if !block[at].trim().is_empty() {
                                parts.push(block[at].trim().to_owned());
                            }
                            at += 1;
                        }
                        run = Some(parts.join(" && "));
                        continue;
                    }
                    run = Some(value.to_owned());
                }
                _ => {}
            }
        }
        at += 1;
    }
    run.map(|run| (name, run))
}

fn step_blocks<'a>(body: &[&'a str]) -> Vec<Vec<&'a str>> {
    let mut blocks = Vec::new();
    let mut current: Vec<&'a str> = Vec::new();
    let mut item_indent = 0;
    for line in body {
        let trimmed = line.trim();
        if current.is_empty() {
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if !trimmed.starts_with('-') {
                break;
            }
            item_indent = indent_of(line);
            current.push(line);
            continue;
        }
        if trimmed.is_empty() {
            current.push(line);
            continue;
        }
        let indent = indent_of(line);
        if indent <= item_indent {
            if trimmed.starts_with('-') && indent == item_indent {
                blocks.push(std::mem::take(&mut current));
                current.push(line);
                continue;
            }
            break;
        }
        current.push(line);
    }
    if !current.is_empty() {
        blocks.push(current);
    }
    blocks
}

fn job_checks(file: &str, job: &str, body: &[&str]) -> Vec<Proposal> {
    let Some(steps) = body.iter().position(|line| line.trim() == "steps:") else {
        return Vec::new();
    };
    let usable: Vec<(Option<String>, String)> = step_blocks(&body[steps + 1..])
        .iter()
        .filter_map(|block| step_parts(block))
        .filter(|(_, command)| {
            !command.is_empty() && !command.contains("${{") && !is_setup(command)
        })
        .collect();
    let base = kebab(job);
    usable
        .iter()
        .enumerate()
        .map(|(index, (name, command))| {
            let named = name.as_deref().map(kebab).filter(|id| !id.is_empty());
            let id = named.unwrap_or_else(|| {
                if usable.len() == 1 {
                    base.clone()
                } else {
                    format!("{base}-{}", index + 1)
                }
            });
            Proposal {
                id,
                command: command.clone(),
                source: format!("ci {file} job {job}"),
            }
        })
        .collect()
}

fn workflow(file: &str, text: &str) -> Vec<Proposal> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    let (mut in_jobs, mut at) = (false, 0);
    while at < lines.len() {
        let line = lines[at];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            at += 1;
            continue;
        }
        let indent = indent_of(line);
        if indent == 0 {
            in_jobs = trimmed == "jobs:";
        } else if in_jobs && indent == 2 && trimmed.ends_with(':') && !trimmed.contains(' ') {
            let job = trimmed.trim_end_matches(':');
            let end = lines[at + 1..]
                .iter()
                .position(|line| {
                    let trimmed = line.trim();
                    !trimmed.is_empty() && !trimmed.starts_with('#') && indent_of(line) <= 2
                })
                .map_or(lines.len(), |offset| at + 1 + offset);
            if JOBS.contains(&job) {
                found.extend(job_checks(file, job, &lines[at + 1..end]));
            }
            at = end;
            continue;
        }
        at += 1;
    }
    found
}

fn ci(dir: &Path) -> Vec<Proposal> {
    let Ok(entries) = std::fs::read_dir(dir.join(".github/workflows")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".yml") || name.ends_with(".yaml"))
        .collect();
    names.sort();
    names
        .iter()
        .flat_map(|name| {
            let text = std::fs::read_to_string(dir.join(".github/workflows").join(name));
            workflow(
                &format!(".github/workflows/{name}"),
                &text.unwrap_or_default(),
            )
        })
        .collect()
}

fn unique(base: &str, seen: &mut HashSet<String>) -> String {
    if seen.insert(base.to_owned()) {
        return base.to_owned();
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base}-{n}");
        if seen.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

#[must_use]
pub(crate) fn proposals(dir: &Path) -> Vec<Proposal> {
    let found = ci(dir);
    if found.is_empty() {
        return stacks::default_checks(dir);
    }
    let mut seen = HashSet::new();
    found
        .into_iter()
        .map(|proposal| Proposal {
            id: unique(&proposal.id, &mut seen),
            ..proposal
        })
        .collect()
}

#[cfg(test)]
mod tests;
