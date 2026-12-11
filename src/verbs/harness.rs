//! `medha harness`: the order to try the agent harnesses in, and the config line that sets it.
//!
//! The order is one `harnesses:` line of `config.md`. `set` leaves exactly one and touches
//! nothing else: a hand-written config keeps every other byte, comments included.

use std::ffi::OsString;

use crate::cli::HarnessArgs;
use crate::config;
use crate::error::MedhaError;
use crate::verbs::{VerbOutput, commit, read_snapshot};

/// The order when `config.md` names none.
const DEFAULT: [&str; 3] = ["claude-code", "hermes", "codex"];

/// The binary each known harness runs as; an unknown name has none.
fn binary(name: &str) -> Option<&'static str> {
    match name {
        "claude-code" => Some("claude"),
        "hermes" => Some("hermes"),
        "codex" => Some("codex"),
        _ => None,
    }
}

fn default_order() -> Vec<String> {
    DEFAULT.iter().map(|name| (*name).to_owned()).collect()
}

/// Whether a file named after `binary` is on `PATH`.
fn installed(binary: &str, env: &dyn Fn(&str) -> Option<OsString>) -> bool {
    let Some(path) = env("PATH") else {
        return false;
    };
    let file = format!("{binary}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&path).any(|dir| dir.join(&file).is_file())
}

/// The names in preference order: the config line, else [`DEFAULT`].
fn preference(env: &dyn Fn(&str) -> Option<OsString>) -> Result<Vec<String>, MedhaError> {
    let path = config::config_file(env)?;
    if !path.is_file() {
        return Ok(default_order());
    }
    let config = config::read_config(&path, env)?;
    Ok(if config.harnesses.is_empty() {
        default_order()
    } else {
        config.harnesses
    })
}

/// The text with its first `harnesses:` line replaced and any later one dropped, or the line added.
fn rewrite(text: &str, value: &str) -> String {
    let mut out = String::with_capacity(text.len() + value.len());
    let mut written = false;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let Some(rest) = body.strip_prefix("harnesses:") else {
            out.push_str(line);
            continue;
        };
        if written {
            continue;
        }
        let comment = rest.find(" #").map_or("", |at| &rest[at + 1..]);
        let head = &rest[..rest.len() - comment.len()];
        let gap = &head[head.trim_end().len()..];
        out.push_str(&format!("harnesses: {value}{gap}{comment}"));
        out.push_str(&line[body.len()..]);
        written = true;
    }
    if !written {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("harnesses: {value}\n"));
    }
    out
}

fn set(
    args: &HarnessArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let names: Vec<String> = args
        .names
        .join(",")
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    if names.is_empty() {
        return Err(MedhaError::Usage(
            "medha harness set needs one or more names".to_owned(),
        ));
    }
    if let Some(unknown) = names.iter().find(|name| binary(name).is_none()) {
        return Err(MedhaError::Contract(format!(
            "unknown harness {unknown}; known: {}",
            DEFAULT.join(", ")
        )));
    }
    let path = config::config_file(env)?;
    if !path.is_file() {
        return Err(MedhaError::Usage(format!(
            "no Medha config at {}: add 'vault: <path>' first (or run /medha-init)",
            path.display()
        )));
    }
    let before = read_snapshot(&path)?;
    let value = names.join(", ");
    let after = rewrite(&String::from_utf8_lossy(&before), &value);
    commit(&path, after.as_bytes(), Some(&before))?;
    Ok(VerbOutput::new(
        format!("harnesses: {value}\n"),
        String::new(),
    ))
}

/// # Errors
/// [`MedhaError::Contract`] for a name the table does not know (exit 4),
/// [`MedhaError::Usage`] for an unknown command or a missing config.
pub fn run(
    args: &HarnessArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    match args.command.as_deref() {
        None => {
            let lines: String = preference(env)?
                .iter()
                .enumerate()
                .map(|(at, name)| {
                    let yes = binary(name).is_some_and(|bin| installed(bin, env));
                    format!("{name}\t{}\t{yes}\n", at + 1)
                })
                .collect();
            Ok(VerbOutput::new(lines, String::new()))
        }
        Some("set") => set(args, env),
        Some(other) => Err(MedhaError::Usage(format!(
            "unknown harness command: {other} (use `medha harness set <names>`)"
        ))),
    }
}
