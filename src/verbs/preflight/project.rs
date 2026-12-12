use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::ledger::Document;
use crate::verbs::{dir_of, frontmatter_value, project_entries, resolve_repo_dir};

pub(super) fn last_segment(raw: &str) -> String {
    let text = raw.trim_end_matches('/');
    let text = text.strip_suffix(".git").unwrap_or(text);
    text.rsplit(['/', ':']).next().unwrap_or(text).to_owned()
}

pub(super) fn project_for(
    vault: &Path,
    repo: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, String> {
    let base = std::fs::canonicalize(repo).ok();
    let name = base
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut found = Vec::new();
    for (_, file) in project_entries(vault).map_err(|err| err.to_string())? {
        let doc = Document::read_file(&file).map_err(|err| err.to_string())?;
        let declared = frontmatter_value(&doc, "repo").unwrap_or("");
        if declared.is_empty() {
            continue;
        }
        let here =
            resolve_repo_dir(&file, declared, env).and_then(|dir| std::fs::canonicalize(dir).ok());
        let matched = match (&here, &base) {
            (Some(here), Some(base)) => here == base,
            _ => last_segment(declared) == name,
        };
        if matched {
            found.push(dir_of(&file));
        }
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(format!(
            "no project in {}/medha for {}",
            vault.display(),
            repo.display()
        )),
        _ => Err(format!(
            "several projects claim {}: {}",
            repo.display(),
            found
                .iter()
                .map(|dir| dir.display().to_string())
                .collect::<Vec<_>>()
                .join(" ")
        )),
    }
}
