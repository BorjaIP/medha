use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::MedhaError;
use crate::ledger::Document;
use crate::text_safety::safe_text;
use crate::verbs::{
    frontmatter_value, git_output, project_entries, read_snapshot, resolve_repo_dir,
};

/// The project whose `repo:` resolves to the git toplevel of the working directory.
pub(super) fn infer_project(
    vault: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, MedhaError> {
    let hint = "pass --project <SLUG>";
    let top = std::env::current_dir()
        .ok()
        .and_then(|cwd| git_output(&cwd, &["rev-parse", "--show-toplevel"]))
        .and_then(|top| std::fs::canonicalize(top).ok())
        .ok_or_else(|| MedhaError::Usage(format!("not inside a git repository; {hint}")))?;
    let mut hits = Vec::new();
    for (_, file) in project_entries(vault)? {
        let doc = Document::from_bytes(&read_snapshot(&file)?)?;
        let repo = frontmatter_value(&doc, "repo").unwrap_or("");
        let here =
            resolve_repo_dir(&file, repo, env).and_then(|dir| std::fs::canonicalize(dir).ok());
        if here.as_deref() == Some(top.as_path()) {
            hits.push(file);
        }
    }
    match <[PathBuf; 1]>::try_from(hits) {
        Ok([file]) => Ok(file),
        Err(hits) if hits.is_empty() => Err(MedhaError::Usage(format!(
            "no project declares repo: {}; {hint}",
            top.display()
        ))),
        Err(_) => Err(MedhaError::Usage(format!(
            "more than one project declares repo: {}; {hint}",
            top.display()
        ))),
    }
}

/// `started <now> · ended · repo <path> · branch <name>` when the project's repository is here
/// (`docs/protocol.md`, the Run line), else what `medha start` writes.
pub(super) fn default_run(
    file: &Path,
    doc: &Document,
    now: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> String {
    let repo = resolve_repo_dir(file, frontmatter_value(doc, "repo").unwrap_or(""), env);
    let branch = repo
        .as_deref()
        .and_then(|dir| git_output(dir, &["rev-parse", "--abbrev-ref", "HEAD"]));
    match (repo, branch) {
        (Some(dir), Some(branch)) => safe_text(&format!(
            "started {now} · ended · repo {} · branch {branch}",
            dir.display()
        )),
        _ => format!("started {now}"),
    }
}
