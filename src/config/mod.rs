use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::MedhaError;
use crate::paths;

mod drivers;
mod words;
pub(crate) use drivers::quota_terms;
pub use drivers::{Driver, expand_argument, read_drivers};
mod land;
pub use land::{LandPolicy, Transport, parse_land, read_land};

pub const DEFAULT_REVIEW_MARKER: &str = "pr-agent:review:full";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultConfig {
    pub default: Option<PathBuf>,
    pub extra: Vec<PathBuf>,
    pub harnesses: Vec<String>,
    pub review: Option<String>,
    pub repo: Option<PathBuf>,
    pub trace_docs: Option<String>,
}

fn home_var() -> &'static str {
    if cfg!(windows) { "USERPROFILE" } else { "HOME" }
}

fn clean_value(raw: &str) -> String {
    let mut value = raw.trim();
    if let Some(at) = value.find(" #") {
        value = value[..at].trim_end();
    }
    let bytes = value.as_bytes();
    if bytes.len() >= 2 && bytes[0] == bytes[bytes.len() - 1] && matches!(bytes[0], b'"' | b'\'') {
        value = &value[1..value.len() - 1];
    }
    value.trim().to_string()
}

#[must_use]
pub fn expand_path(value: &str, env: &dyn Fn(&str) -> Option<OsString>) -> PathBuf {
    let home = env(home_var()).filter(|home| !home.is_empty());
    let mut text = match (value, home) {
        ("~", Some(home)) => PathBuf::from(home).to_string_lossy().into_owned(),
        (rest, Some(home)) if rest.starts_with("~/") || rest.starts_with("~\\") => {
            let mut path = PathBuf::from(home);
            path.push(&rest[2..]);
            path.to_string_lossy().into_owned()
        }
        (other, _) => other.to_string(),
    };
    while text.len() > 1 && text.ends_with('/') {
        text.pop();
    }
    PathBuf::from(text)
}

#[must_use]
pub fn parse_config(text: &str, env: &dyn Fn(&str) -> Option<OsString>) -> VaultConfig {
    let mut default = String::new();
    let mut extra: Vec<String> = Vec::new();
    let mut harnesses: Vec<String> = Vec::new();
    let mut review = String::new();
    let mut repo = String::new();
    let mut trace_docs = String::new();
    let mut in_list = false;
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.split(" #").next().unwrap_or("").trim_end();
        let item = line.trim_start();
        if item.is_empty() || item.starts_with('#') || item.trim_end() == "---" {
            continue;
        }
        let indented = line.starts_with([' ', '\t']);

        if !indented && let Some(inline) = item.strip_prefix("vaults:") {
            in_list = true;
            let inline = clean_value(inline);
            let inline = inline
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
                .unwrap_or(&inline);
            for part in inline.split(',') {
                let value = clean_value(part);
                if !value.is_empty() {
                    extra.push(value);
                }
            }
            continue;
        }
        if in_list && let Some(entry) = item.strip_prefix("- ") {
            let value = clean_value(entry);
            if !value.is_empty() {
                extra.push(value);
            }
            continue;
        }
        in_list = false;
        if !indented && let Some(value) = item.strip_prefix("harnesses:") {
            harnesses = value
                .split(',')
                .map(clean_value)
                .filter(|name| !name.is_empty())
                .collect();
            continue;
        }
        if !indented && let Some(value) = item.strip_prefix("vault:") {
            default = clean_value(value);
        }
        if !indented && let Some(value) = item.strip_prefix("review:") {
            review = clean_value(value);
        }
        if !indented && let Some(value) = item.strip_prefix("repo:") {
            repo = clean_value(value);
        }
        if !indented && let Some(value) = item.strip_prefix("trace.docs:") {
            trace_docs = clean_value(value);
        }
    }
    VaultConfig {
        default: (!default.is_empty()).then(|| expand_path(&default, env)),
        extra: extra.iter().map(|value| expand_path(value, env)).collect(),
        harnesses,
        review: (!review.is_empty()).then_some(review),
        trace_docs: (!trace_docs.is_empty()).then_some(trace_docs),
        repo: (!repo.is_empty()).then(|| expand_path(&repo, env)),
    }
}

pub fn read_config(
    path: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VaultConfig, MedhaError> {
    let bytes = std::fs::read(path)
        .map_err(|err| MedhaError::Usage(format!("cannot read {}: {err}", path.display())))?;
    Ok(parse_config(&String::from_utf8_lossy(&bytes), env))
}

pub fn config_file(env: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf, MedhaError> {
    paths::config_path(env, cfg!(windows))
}

fn env_vaults(env: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let Some(value) = env(paths::ENV_VAULTS).filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    std::env::split_paths(&value)
        .map(|path| expand_path(&path.to_string_lossy(), env))
        .collect()
}

pub fn resolve_vault(
    explicit: Option<&Path>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, MedhaError> {
    let config_path = config_file(env)?;
    let config = if config_path.is_file() {
        Some(read_config(&config_path, env)?)
    } else {
        None
    };

    let Some(explicit) = explicit else {
        let Some(config) = config else {
            return Err(MedhaError::Usage(format!(
                "no Medha config at {}: add 'vault: <path>' to it (or run /medha-init)",
                config_path.display()
            )));
        };
        let Some(default) = config.default else {
            return Err(MedhaError::Usage(format!(
                "no 'vault:' value in {}",
                config_path.display()
            )));
        };
        if !default.is_dir() {
            return Err(MedhaError::Usage(format!(
                "vault not found: {} (from {})",
                default.display(),
                config_path.display()
            )));
        }
        return Ok(default);
    };

    let expanded = expand_path(&explicit.to_string_lossy(), env);
    let wanted = std::fs::canonicalize(&expanded)
        .ok()
        .filter(|path| path.is_dir())
        .ok_or_else(|| MedhaError::Usage(format!("vault not found: {}", explicit.display())))?;
    let mut candidates = env_vaults(env);
    if let Some(config) = &config {
        candidates.extend(config.default.iter().chain(config.extra.iter()).cloned());
    }
    let mut permitted: Vec<PathBuf> = candidates
        .iter()
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .collect();
    permitted.sort();
    permitted.dedup();
    if permitted.iter().any(|base| wanted.starts_with(base)) {
        return Ok(wanted);
    }
    let listed = if permitted.is_empty() {
        "none".to_string()
    } else {
        permitted
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    Err(MedhaError::Usage(format!(
        "vault not allowed: {}. Medha writes only inside the vault named in {} and the paths \
         listed under 'vaults:' there or in MEDHA_VAULTS (allowed: {listed}). Add it to that list \
         if you own the machine.",
        wanted.display(),
        config_path.display()
    )))
}

pub fn project_file(vault: &Path, project: &str) -> Result<PathBuf, MedhaError> {
    if !crate::verbs::is_kebab_slug(project) {
        return Err(MedhaError::Usage(format!(
            "project must be kebab-case: {project}"
        )));
    }
    Ok(vault.join("medha").join(project).join("project.md"))
}

#[cfg(test)]
mod tests;
