use std::collections::BTreeSet;
use std::path::Path;

use crate::ledger::model::{BlockKind, TaskBlock};
use crate::lock::sha256_hex;

pub const SEP: &str = " · ";
pub const KEYS: [&str; 8] = [
    "id", "kind", "title", "required", "timeout", "run", "path", "text",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Command,
    FileExists,
    FileContains,
    Manual,
}

impl Kind {
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "command" => Some(Self::Command),
            "file-exists" => Some(Self::FileExists),
            "file-contains" => Some(Self::FileContains),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::FileExists => "file-exists",
            Self::FileContains => "file-contains",
            Self::Manual => "manual",
        }
    }

    #[must_use]
    pub const fn needs(self) -> &'static [&'static str] {
        match self {
            Self::Command => &["run"],
            Self::FileExists => &["path"],
            Self::FileContains => &["path", "text"],
            Self::Manual => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub id: String,
    pub kind: Kind,
    pub title: Option<String>,
    pub required: bool,
    pub timeout: Option<u64>,
    pub run: Option<String>,
    pub path: Option<String>,
    pub text: Option<String>,
}

impl Check {
    #[must_use]
    pub fn canonical(&self) -> String {
        let mut out = format!("id: {} · kind: {}", self.id, self.kind.as_str());
        if let Some(title) = &self.title {
            out.push_str(&format!("{SEP}title: {title}"));
        }
        if !self.required {
            out.push_str(&format!("{SEP}required: no"));
        }
        if let Some(timeout) = self.timeout {
            out.push_str(&format!("{SEP}timeout: {timeout}"));
        }
        if let Some(run) = &self.run {
            out.push_str(&format!("{SEP}run: {run}"));
        }
        if let Some(path) = &self.path {
            out.push_str(&format!("{SEP}path: {path}"));
        }
        if let Some(text) = &self.text {
            out.push_str(&format!("{SEP}text: {text}"));
        }
        out
    }
}

fn kebab(id: &str) -> bool {
    !id.is_empty()
        && id.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

fn fields(text: &str) -> Result<Vec<(&str, &str)>, String> {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for segment in text.split(SEP) {
        let Some((key, value)) = segment.split_once(':') else {
            return Err(format!(
                "'{}' is not `key: value` (a value cannot contain `{SEP}`)",
                segment.trim()
            ));
        };
        let (key, value) = (key.trim(), value.trim());
        if !KEYS.contains(&key) {
            return Err(format!("unknown key `{key}` (one of: {})", KEYS.join(", ")));
        }
        if value.is_empty() {
            return Err(format!("`{key}:` is empty"));
        }
        if !seen.insert(key) {
            return Err(format!("`{key}:` appears twice"));
        }
        found.push((key, value));
    }
    Ok(found)
}

fn take<'a>(found: &mut Vec<(&'a str, &'a str)>, key: &str) -> Option<&'a str> {
    let at = found.iter().position(|(name, _)| *name == key)?;
    Some(found.remove(at).1)
}

fn number(value: &str) -> Result<u64, String> {
    match value.parse::<u64>() {
        Ok(secs) if secs > 0 => Ok(secs),
        _ => Err(format!("`timeout:` is a number of seconds, not `{value}`")),
    }
}

pub fn parse(line: &str) -> Result<Check, String> {
    let text = line.trim();
    if text.bytes().any(|b| matches!(b, b'\r' | b'\n' | 0)) {
        return Err("a check is one line".to_owned());
    }
    let mut found = fields(text)?;
    let id = take(&mut found, "id").ok_or_else(|| "missing `id:`".to_owned())?;
    if !kebab(id) {
        return Err(format!(
            "id `{id}` is not kebab-case (pattern: ^[a-z0-9]+(-[a-z0-9]+)*$)"
        ));
    }
    let name = take(&mut found, "kind").ok_or_else(|| "missing `kind:`".to_owned())?;
    let kind = Kind::parse(name).ok_or_else(|| {
        format!("unknown kind `{name}` (command, file-exists, file-contains, manual)")
    })?;
    let allowed: &[&str] = match kind {
        Kind::Command => &["id", "kind", "title", "required", "timeout", "run"],
        Kind::FileExists => &["id", "kind", "title", "required", "path"],
        Kind::FileContains => &["id", "kind", "title", "required", "path", "text"],
        Kind::Manual => &["id", "kind", "title", "required"],
    };
    if let Some((key, _)) = found.iter().find(|(key, _)| !allowed.contains(key)) {
        return Err(format!(
            "`{key}:` means nothing on a {} check",
            kind.as_str()
        ));
    }
    let title = take(&mut found, "title").map(str::to_owned);
    let required = match take(&mut found, "required") {
        None | Some("yes") => true,
        Some("no") => false,
        Some(other) => return Err(format!("`required:` is `yes` or `no`, not `{other}`")),
    };
    let timeout = take(&mut found, "timeout").map(number).transpose()?;
    let run = take(&mut found, "run").map(str::to_owned);
    let path = take(&mut found, "path").map(str::to_owned);
    let text = take(&mut found, "text").map(str::to_owned);
    for key in kind.needs() {
        let present = match *key {
            "run" => run.is_some(),
            "path" => path.is_some(),
            _ => text.is_some(),
        };
        if !present {
            return Err(format!("a {} check needs `{key}:`", kind.as_str()));
        }
    }
    if let Some(path) = &path
        && (path.starts_with('/') || path.split('/').any(|part| part == ".."))
    {
        return Err(format!(
            "path `{path}` is not relative and inside the checkout"
        ));
    }
    Ok(Check {
        id: id.to_owned(),
        kind,
        title,
        required,
        timeout,
        run,
        path,
        text,
    })
}

pub fn parse_all(lines: &[&str]) -> Result<Vec<Check>, String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for line in lines {
        let check = parse(line)?;
        if !seen.insert(check.id.clone()) {
            return Err(format!("duplicate id `{}`", check.id));
        }
        out.push(check);
    }
    Ok(out)
}

#[must_use]
pub fn task_lines(task: &TaskBlock) -> Vec<&str> {
    task.blocks_of(&BlockKind::Check)
        .map(|block| block.value.as_str())
        .collect()
}

#[must_use]
pub fn project_lines(text: &str) -> Vec<&str> {
    let mut inside = false;
    let mut lines = Vec::new();
    for line in text.lines() {
        if line.starts_with("## ") {
            inside = line.trim_end() == "## Checks";
            continue;
        }
        if !inside {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed.strip_prefix("- ") {
            Some(item) => lines.push(item.trim()),
            None => break,
        }
    }
    lines
}

pub fn project_checks(project_dir: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(project_dir.join("verify.md")) else {
        return Vec::new();
    };
    project_lines(&text)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[must_use]
pub fn canonical_line(line: &str) -> String {
    parse(line).map_or_else(|_| line.trim().to_owned(), |check| check.canonical())
}

#[must_use]
pub fn canonical_join<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    lines
        .into_iter()
        .map(canonical_line)
        .collect::<Vec<_>>()
        .join("\n")
}

#[must_use]
pub fn digest(project: &[&str], task: &[&str]) -> String {
    let joined = canonical_join(project.iter().copied().chain(task.iter().copied()));
    let mut hex = sha256_hex(joined.as_bytes());
    hex.truncate(12);
    hex
}

#[must_use]
pub fn segment(project_dir: &Path, task: &TaskBlock) -> String {
    let owned = project_checks(project_dir);
    let project: Vec<&str> = owned.iter().map(String::as_str).collect();
    let task = task_lines(task);
    if project.is_empty() && task.is_empty() {
        return String::new();
    }
    format!("{SEP}checks:{}", digest(&project, &task))
}

#[cfg(test)]
mod tests;
