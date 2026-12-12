//! Asking the forge for a pull request's review: which comment counts, and the
//! `owner/repo` that comment is asked of.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::verbs::{frontmatter_value, git_output, resolve_repo_dir};

/// The marker `config.md` names, or its default.
pub(super) fn marker_of(env: &dyn Fn(&str) -> Option<OsString>) -> String {
    let Ok(path) = config::config_file(env) else {
        return config::DEFAULT_REVIEW_MARKER.to_owned();
    };
    let Ok(config) = config::read_config(&path, env) else {
        return config::DEFAULT_REVIEW_MARKER.to_owned();
    };
    config
        .review
        .unwrap_or_else(|| config::DEFAULT_REVIEW_MARKER.to_owned())
}

fn is_slug(raw: &str) -> bool {
    let mut parts = raw.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !owner.is_empty()
        && !name.is_empty()
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
}

fn slug_from_remote(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    let mut parts = url.rsplit(['/', ':']);
    let name = parts.next()?;
    let owner = parts.next()?;
    (!owner.is_empty() && !name.is_empty()).then(|| format!("{owner}/{name}"))
}

/// `owner/repo` of the project: `repo:` when it is already a slug, else the
/// `origin` of the checkout `repo:` names. The error is the sentence a contract
/// refusal carries.
pub(super) fn repo_slug(
    file: &Path,
    doc: &Document,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<String, String> {
    let no_repo = || {
        format!(
            "{} has no `repo:` this machine can turn into owner/repo",
            file.display()
        )
    };
    let raw = frontmatter_value(doc, "repo")
        .filter(|value| !value.is_empty())
        .ok_or_else(no_repo)?;
    if is_slug(raw) {
        return Ok(raw.to_owned());
    }
    let dir = resolve_repo_dir(file, raw, env).ok_or_else(no_repo)?;
    let url = git_output(&dir, &["remote", "get-url", "origin"]).ok_or_else(no_repo)?;
    slug_from_remote(&url).ok_or_else(no_repo)
}

/// The body of the comment on `pr` that carries `marker`, or `None` when no
/// comment carries it. `gh` pages the list, so a marker past the first page is
/// found.
pub(super) fn review_body(repo: &str, pr: u64, marker: &str) -> Result<Option<String>, MedhaError> {
    let path = format!("repos/{repo}/issues/{pr}/comments");
    let out = Command::new("gh")
        .args(["api", "--paginate", "--slurp", &path])
        .stdin(Stdio::null())
        .output()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => {
                MedhaError::Usage("gh is not on PATH (use --body-file)".to_owned())
            }
            _ => MedhaError::Failure(format!("cannot run gh: {err}")),
        })?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        let line = said
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("gh api failed");
        return Err(MedhaError::Failure(format!(
            "gh api {path}: {}",
            line.trim()
        )));
    }
    let comments: Value = serde_json::from_slice(&out.stdout)
        .map_err(|err| MedhaError::Failure(format!("gh api answered nothing usable: {err}")))?;
    let mut pages: Vec<&Value> = Vec::new();
    for page in comments.as_array().map(Vec::as_slice).unwrap_or_default() {
        match page.as_array() {
            Some(comments) => pages.extend(comments),
            None => pages.push(page),
        }
    }
    Ok(pages
        .into_iter()
        .find_map(|comment| {
            comment
                .get("body")
                .and_then(Value::as_str)
                .filter(|body| body.contains(marker))
        })
        .map(str::to_owned))
}
