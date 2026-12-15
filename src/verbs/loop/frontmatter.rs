use std::collections::HashSet;
use std::path::Path;

use crate::budget;
use crate::error::MedhaError;

use super::format::{digits, scalar};

pub(super) fn problem(path: &Path, line: Option<usize>, message: &str) -> MedhaError {
    MedhaError::Contract(match line {
        Some(line) => format!("{}:{line}: {message}", path.display()),
        None => format!("{}: {message}", path.display()),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Dim {
    Tokens,
    Wall,
    Calls,
    Attempts,
}

pub(super) fn cap(
    path: &Path,
    line: usize,
    key: &str,
    dim: Dim,
    value: &str,
    suffix: &str,
) -> Result<u64, MedhaError> {
    let unreadable = || problem(path, Some(line), &format!("{key}: cannot read \"{value}\""));
    if value.contains(',') {
        return Err(unreadable());
    }
    if !suffix.is_empty() && !digits(value) {
        return Err(unreadable());
    }
    let parsed = budget::parse_budget(&format!("{value}{suffix}")).map_err(|_| unreadable())?;
    let amount = match dim {
        Dim::Tokens => parsed.tokens,
        Dim::Wall => parsed.wall,
        Dim::Calls => parsed.calls,
        Dim::Attempts => parsed.attempts,
    };
    amount.ok_or_else(unreadable)
}

pub(super) fn stage(
    path: &Path,
    line: usize,
    name: &str,
    value: &str,
    seen: &mut HashSet<(String, String)>,
) -> Result<(), MedhaError> {
    let fail = |message: String| problem(path, Some(line), &message);
    let Some(inner) = value
        .strip_prefix('{')
        .and_then(|text| text.strip_suffix('}'))
    else {
        return Err(fail(format!(
            "stages.{name}: expected {{model: <name>, tokens: <cap>}}"
        )));
    };
    let mut model = String::new();
    for item in inner.split(',') {
        let Some((key, rest)) = item_key(item) else {
            return Err(fail(format!("stages.{name}: cannot read \"{item}\"")));
        };
        if !seen.insert((name.to_owned(), key.to_owned())) {
            return Err(fail(format!("stages.{name}.{key} is declared twice")));
        }
        let value = scalar(rest).map_err(|why| fail(format!("stages.{name}.{key}: {why}")))?;
        if key == "model" {
            model = value;
        } else if key == "tokens" {
            cap(
                path,
                line,
                &format!("stages.{name}.tokens"),
                Dim::Tokens,
                &value,
                "",
            )?;
        } else {
            return Err(fail(format!("unknown key stages.{name}.{key}")));
        }
    }
    if model.is_empty() {
        return Err(fail(format!("stages.{name}: a stage needs a model")));
    }
    Ok(())
}

fn item_key(item: &str) -> Option<(&str, &str)> {
    let trimmed = item.trim_start_matches([' ', '\t']);
    let mut end = 0;
    for c in trimmed.chars() {
        if c.is_ascii_lowercase() || c == '_' {
            end += 1;
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    let rest = trimmed[end..].trim_start_matches([' ', '\t']);
    let rest = rest.strip_prefix(':')?;
    Some((&trimmed[..end], rest))
}

pub(super) fn key_at(line: &str, indented: bool) -> Option<(&str, &str)> {
    let mut rest = line;
    if indented {
        rest = rest.strip_prefix([' ', '\t'])?;
        rest = rest.trim_start_matches([' ', '\t']);
    } else if rest.starts_with([' ', '\t']) {
        return None;
    }
    let first = rest.chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    let mut end = first.len_utf8();
    for (at, c) in rest.char_indices().skip(1) {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            end = at + c.len_utf8();
        } else {
            break;
        }
    }
    let mut at = end;
    if indented {
        while matches!(rest.as_bytes().get(at), Some(b' ' | b'\t')) {
            at += 1;
        }
    }
    if rest.as_bytes().get(at) != Some(&b':') {
        return None;
    }
    Some((&rest[..end], &rest[at + 1..]))
}
