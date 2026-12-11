//! `config.md` and the vault allow-list.
//!
//! The file is read line by line, with or without `---` fences:
//!
//! ```text
//! vault: ~/vault            # the vault used when a call names none
//! vaults: [/a, /b]          # or one `  - /path` per line: the other vaults a call may name
//! harnesses: hermes, codex  # the order `medha harness` reports and `harness set` rewrites
//! ```
//!
//! A call may name only the default vault, a vault listed under `vaults:`, one
//! named in `MEDHA_VAULTS`, or a folder inside any of them; a verb that can be
//! driven by a model must not be able to name an arbitrary folder and have
//! `medha/*/project.md` written there.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::MedhaError;
use crate::paths;

/// What `config.md` says about vaults, with `~` already expanded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultConfig {
    /// `vault:`
    pub default: Option<PathBuf>,
    /// `vaults:`
    pub extra: Vec<PathBuf>,
    /// `harnesses:`; empty means the default order.
    pub harnesses: Vec<String>,
}

fn home_var() -> &'static str {
    if cfg!(windows) { "USERPROFILE" } else { "HOME" }
}

/// Strip spaces, a trailing ` # comment` and one pair of matching quotes.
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

/// Expand a leading `~` or `~/` with the home directory, and drop a trailing
/// `/` (the root excepted).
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

/// Parse the text of a `config.md`.
#[must_use]
pub fn parse_config(text: &str, env: &dyn Fn(&str) -> Option<OsString>) -> VaultConfig {
    let mut default = String::new();
    let mut extra: Vec<String> = Vec::new();
    let mut harnesses: Vec<String> = Vec::new();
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
    }
    VaultConfig {
        default: (!default.is_empty()).then(|| expand_path(&default, env)),
        extra: extra.iter().map(|value| expand_path(value, env)).collect(),
        harnesses,
    }
}

/// What runs after a task clears `land.threshold`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Transport {
    /// `gh pr merge --squash --delete-branch`, the default: the forge keeps the record.
    #[default]
    Pr,
    /// `git push origin HEAD:main`, for a repository that wants no pull request.
    Push,
    /// Nothing: the score is printed and the task stays in review.
    None,
}

impl Transport {
    /// The word `land.transport` takes.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pr => "pr",
            Self::Push => "push",
            Self::None => "none",
        }
    }
}

/// The `land.*` lines: what may land itself, and where a run may be judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LandPolicy {
    /// The minimum score `medha queue --land` accepts, 0 to 100.
    pub threshold: u8,
    /// Where a task that clears it goes.
    pub transport: Transport,
    /// Whether `medha verify` may judge a `checkout:` outside the repository root.
    pub allow_outside: bool,
}

impl Default for LandPolicy {
    fn default() -> Self {
        Self {
            threshold: 80,
            transport: Transport::Pr,
            allow_outside: false,
        }
    }
}

/// Parse the top-level `land.*` lines of a `config.md`.
///
/// # Errors
/// [`MedhaError::Usage`] (exit 2) for a threshold outside 0-100, a transport that is
/// not `pr`, `push` or `none`, or an `allow_outside` that is not `true` or `false`.
pub fn parse_land(text: &str) -> Result<LandPolicy, MedhaError> {
    let mut policy = LandPolicy::default();
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.split(" #").next().unwrap_or("").trim_end();
        let item = line.trim_start();
        if item.is_empty()
            || item.starts_with('#')
            || item.trim_end() == "---"
            || line.starts_with([' ', '\t'])
        {
            continue;
        }
        if let Some(value) = item.strip_prefix("land.threshold:") {
            let value = clean_value(value);
            policy.threshold = value
                .parse::<u8>()
                .ok()
                .filter(|threshold| *threshold <= 100)
                .ok_or_else(|| {
                    MedhaError::Usage(format!(
                        "land.threshold must be an integer 0-100, got '{value}'"
                    ))
                })?;
        }
        if let Some(value) = item.strip_prefix("land.allow_outside:") {
            let value = clean_value(value);
            policy.allow_outside = value.parse().map_err(|_| {
                MedhaError::Usage(format!(
                    "land.allow_outside must be true or false, got '{value}'"
                ))
            })?;
        }
        if let Some(value) = item.strip_prefix("land.transport:") {
            let value = clean_value(value);
            policy.transport = match value.as_str() {
                "pr" => Transport::Pr,
                "push" => Transport::Push,
                "none" => Transport::None,
                other => {
                    return Err(MedhaError::Usage(format!(
                        "land.transport must be pr, push or none, got '{other}'"
                    )));
                }
            };
        }
    }
    Ok(policy)
}

/// The landing policy of this environment: the defaults when there is no config file.
///
/// # Errors
/// [`MedhaError::Usage`] when the config cannot be read or a `land.*` line is invalid.
pub fn read_land(env: &dyn Fn(&str) -> Option<OsString>) -> Result<LandPolicy, MedhaError> {
    let path = config_file(env)?;
    if !path.is_file() {
        return Ok(LandPolicy::default());
    }
    let bytes = std::fs::read(&path)
        .map_err(|err| MedhaError::Usage(format!("cannot read {}: {err}", path.display())))?;
    parse_land(&String::from_utf8_lossy(&bytes))
}

/// Read and parse the config file.
///
/// # Errors
/// [`MedhaError::Usage`] when the file cannot be read.
pub fn read_config(
    path: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VaultConfig, MedhaError> {
    let bytes = std::fs::read(path)
        .map_err(|err| MedhaError::Usage(format!("cannot read {}: {err}", path.display())))?;
    Ok(parse_config(&String::from_utf8_lossy(&bytes), env))
}

/// The config file path for this environment.
///
/// # Errors
/// [`MedhaError::Usage`] when no base directory can be found.
pub fn config_file(env: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf, MedhaError> {
    paths::config_path(env, cfg!(windows))
}

/// The paths `MEDHA_VAULTS` names, one per entry (`:`-separated, `;` on Windows).
fn env_vaults(env: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let Some(value) = env(paths::ENV_VAULTS).filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    std::env::split_paths(&value)
        .map(|path| expand_path(&path.to_string_lossy(), env))
        .collect()
}

/// The vault a verb works in: `explicit` (`--vault`) when the owner allowed it,
/// else the configured default.
///
/// # Errors
/// [`MedhaError::Usage`] (exit 2): no config or no `vault:` when none is named,
/// a vault that does not exist, or one that is not allowed.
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

/// `<vault>/medha/<project>/project.md`.
///
/// # Errors
/// [`MedhaError::Usage`] when `project` is not a kebab-case slug (it names a
/// folder, so it must not climb out of `medha/`).
pub fn project_file(vault: &Path, project: &str) -> Result<PathBuf, MedhaError> {
    if !crate::verbs::is_kebab_slug(project) {
        return Err(MedhaError::Usage(format!(
            "project must be kebab-case: {project}"
        )));
    }
    Ok(vault.join("medha").join(project).join("project.md"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(name: &str) -> Option<OsString> {
        (name == home_var()).then(|| OsString::from("/home/u"))
    }

    #[test]
    fn reads_default_and_both_list_forms() {
        let block =
            "---\nvault: \"~/vault\"\nvaults:\n  - /a\n  - '/b/'   # comment\ndelivery:\n---\n";
        let config = parse_config(block, &env);
        assert_eq!(config.default, Some(PathBuf::from("/home/u/vault")));
        assert_eq!(config.extra, vec![PathBuf::from("/a"), PathBuf::from("/b")]);

        let inline = parse_config("vault: /v\nvaults: [/a, ~/b]\n", &env);
        assert_eq!(inline.default, Some(PathBuf::from("/v")));
        assert_eq!(
            inline.extra,
            vec![PathBuf::from("/a"), PathBuf::from("/home/u/b")]
        );
    }

    #[test]
    fn indented_vault_keys_and_a_missing_value_are_ignored() {
        let config = parse_config("delivery:\n  vault: /nope\nvault:\n", &env);
        assert_eq!(config.default, None);
        assert!(config.extra.is_empty());
    }

    #[test]
    fn the_harness_order_is_a_comma_separated_line() {
        let config = parse_config(
            "vault: /v\nharnesses: hermes, 'codex'  # the two installed\ndelivery:\n",
            &env,
        );
        assert_eq!(config.harnesses, vec!["hermes", "codex"]);

        let empty = parse_config("vault: /v\n", &env);
        assert!(empty.harnesses.is_empty());
    }

    #[test]
    fn the_land_policy_defaults_and_refuses_what_it_cannot_read() {
        assert_eq!(parse_land("vault: /v\n").ok(), Some(LandPolicy::default()));
        assert_eq!(LandPolicy::default().threshold, 80);
        assert_eq!(LandPolicy::default().transport, Transport::Pr);

        let set = parse_land("land.threshold: 60\nland.transport: push\n");
        assert_eq!(
            set.ok()
                .map(|policy| (policy.threshold, policy.transport.as_str())),
            Some((60, "push"))
        );
        assert_eq!(
            parse_land("land.transport: none\n")
                .ok()
                .map(|policy| policy.transport),
            Some(Transport::None)
        );

        assert!(!LandPolicy::default().allow_outside);
        assert_eq!(
            parse_land("land.allow_outside: true\n")
                .ok()
                .map(|policy| policy.allow_outside),
            Some(true)
        );
        assert!(parse_land("land.allow_outside: yes\n").is_err());

        assert!(parse_land("land.threshold: 101\n").is_err());
        assert!(parse_land("land.threshold: -1\n").is_err());
        assert!(parse_land("land.threshold: plenty\n").is_err());
        assert!(parse_land("land.transport: carrier-pigeon\n").is_err());
        assert_eq!(
            parse_land("  land.transport: push\n")
                .ok()
                .map(|policy| policy.transport),
            Some(Transport::Pr),
            "an indented key belongs to another section"
        );
    }
}
