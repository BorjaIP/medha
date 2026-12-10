use std::path::Path;

use chrono::{NaiveDate, TimeDelta};

use super::{Ctx, load};
use crate::error::MedhaError;
use crate::verbs::done::normalize_words;
use crate::verbs::{VerbOutput, dir_of, find_project_in_vault};

fn collect_markdown(dir: &Path, all: &mut String) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            collect_markdown(&path, all);
        } else if path.extension().is_some_and(|ext| ext == "md")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            all.push(' ');
            all.push_str(&text);
        }
    }
}

fn rules_text(roots: &[&Path]) -> String {
    let mut all = String::new();
    for root in roots {
        collect_markdown(&root.join("docs"), &mut all);
        if let Ok(text) = std::fs::read_to_string(root.join("loop.md")) {
            all.push(' ');
            all.push_str(&text);
        }
    }
    format!(" {} ", normalize_words(&all))
}

fn lesson_head(line: &str) -> Option<(&str, &str, &str)> {
    let rest = line.strip_prefix("- ")?;
    let day = rest.get(..10)?;
    NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let (slug, text) = rest[10..].strip_prefix(" · `")?.split_once("` · ")?;
    let slug_ok = !slug.is_empty()
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    slug_ok.then_some((day, slug, text))
}

fn lesson_rows(text: &str) -> Vec<(String, String, String)> {
    let mut rows: Vec<(String, String, String)> = Vec::new();
    let mut open = false;
    for line in text.lines().map(|line| line.trim_end_matches('\r')) {
        if let Some((day, slug, text)) = lesson_head(line) {
            rows.push((day.to_owned(), slug.to_owned(), text.to_owned()));
            open = true;
        } else if open && line.starts_with([' ', '\t']) && !line.trim().is_empty() {
            if let Some(last) = rows.last_mut() {
                last.2.push(' ');
                last.2.push_str(line.trim());
            }
        } else {
            open = false;
        }
    }
    rows
}

fn blind_spot(project: &str, line: &str) -> Option<String> {
    let line = line.trim_start_matches([' ', '\t']);
    let line = line
        .strip_prefix('-')
        .map_or(line, |rest| rest.trim_start_matches([' ', '\t']));
    let line = line.strip_prefix("kpi::")?.trim_start_matches([' ', '\t']);
    let marker = |key: &str| format!("{key}::");
    let split_at = |text: &str, keys: &[&str]| {
        keys.iter()
            .filter_map(|key| {
                text.match_indices(&marker(key))
                    .find(|(at, _)| text[..*at].ends_with([' ', '\t']))
                    .map(|(at, _)| at)
            })
            .min()
    };
    let command = match split_at(line, &["direction", "blind", "value"]) {
        Some(at) => line[..at].trim_end_matches([' ', '\t']),
        None => line,
    };
    let after_last = |key: &str| {
        line.rmatch_indices(&marker(key))
            .find(|(at, _)| line[..*at].ends_with([' ', '\t']))
            .map(|(at, found)| line[at + found.len()..].trim_start_matches([' ', '\t']))
    };
    let blind = after_last("blind").map_or_else(
        || "(no blind:: declared; medha-lint fails this)".to_owned(),
        |text| match split_at(text, &["value"]) {
            Some(at) => text[..at].trim_end_matches([' ', '\t']).to_owned(),
            None => text.to_owned(),
        },
    );
    let value = after_last("value").map_or("unknown", |text| text.trim_end());
    Some(format!(
        "{project}: kpi {command}: {value} · blind: {blind}"
    ))
}

pub(super) fn run(ctx: &Ctx, only: Option<&str>) -> Result<VerbOutput, MedhaError> {
    if let Some(only) = only {
        find_project_in_vault(&ctx.vault, only)?;
    }
    let cutoff = (ctx.clock.now() - TimeDelta::days(7))
        .format("%Y-%m-%d")
        .to_string();
    let (mut recent, mut old, mut blind) = (Vec::new(), Vec::new(), Vec::new());
    for project in load(&ctx.vault, only, ctx.env)? {
        let dir = dir_of(&project.file);
        if let Ok(text) = std::fs::read_to_string(dir.join("notes").join("lessons.md")) {
            let mut roots = vec![dir.as_path()];
            roots.extend(project.repo.as_deref());
            let rules = rules_text(&roots);
            for (day, slug, text) in lesson_rows(&text) {
                let line = format!("{day} · {slug} · {text}");
                if day >= cutoff {
                    recent.push(line);
                    continue;
                }
                let words = normalize_words(&text);
                let prefix: Vec<&str> = words.split(' ').take(6).collect();
                if !rules.contains(&format!(" {} ", prefix.join(" "))) {
                    old.push(line);
                }
            }
        }
        if let Ok(text) = std::fs::read_to_string(dir.join("loop.md")) {
            blind.extend(
                text.lines()
                    .filter_map(|line| blind_spot(&project.name, line)),
            );
        }
    }
    recent.sort();
    old.sort();
    let mut out = String::new();
    if recent.is_empty() {
        out.push_str("no lessons this week\n");
    }
    for line in recent
        .iter()
        .chain(["candidates for a rule:".to_owned()].iter())
        .chain(&old)
    {
        out.push_str(line);
        out.push('\n');
    }
    for line in &blind {
        out.push_str(line);
        out.push('\n');
    }
    Ok(VerbOutput::new(out, String::new()))
}
