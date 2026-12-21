use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::cli::{Cli, LoopArgs};
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::lock::LockOptions;
use crate::verbs::{self, dir_of, git_output, io_failure, run_dir};

use super::contract::Contract;

pub(super) struct World {
    pub(super) tree: Option<PathBuf>,
    pub(super) dir: PathBuf,
    pub(super) note: PathBuf,
    pub(super) loop_md: PathBuf,
    pub(super) log: PathBuf,
    pub(super) doc: Document,
    pub(super) contract: Contract,
}

impl World {
    pub(super) fn run_dir(&self) -> PathBuf {
        self.tree
            .clone()
            .unwrap_or_else(|| run_dir(&self.dir, &self.doc))
    }

    pub(super) fn options(
        &self,
        cli: &Cli,
        env: &dyn Fn(&str) -> Option<OsString>,
    ) -> Result<LockOptions, MedhaError> {
        Ok(LockOptions::from_env(env, cli.wait.as_deref())?)
    }
}

fn last_segment(text: &str) -> String {
    let trimmed = text.trim_end_matches('/');
    let trimmed = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let base = trimmed.rsplit('/').next().unwrap_or(trimmed);
    base.rsplit(':').next().unwrap_or(base).to_owned()
}

pub(crate) fn find_project(
    cli: &Cli,
    selected: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, MedhaError> {
    if let Some(selected) = selected {
        let direct = Path::new(selected);
        if direct.join("project.md").is_file() {
            return Ok(direct.to_path_buf());
        }
        let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
        let joined = vault.join("medha").join(selected);
        if joined.join("project.md").is_file() {
            return Ok(joined);
        }
        return verbs::find_project_in_vault(&vault, selected).map(|file| dir_of(&file));
    }
    let cwd = std::env::current_dir().map_err(|err| io_failure(Path::new("."), &err))?;
    if cwd.join("project.md").is_file() && cwd.join("loop.md").is_file() {
        return Ok(cwd);
    }
    let Some(top) = git_output(&cwd, &["rev-parse", "--show-toplevel"]) else {
        return Err(MedhaError::Usage(
            "not in a repository: pass --project <name|dir>".to_owned(),
        ));
    };
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let mut found: Option<PathBuf> = None;
    for (_, note) in verbs::project_entries(&vault)? {
        let Ok(doc) = Document::read_file(&note) else {
            continue;
        };
        let project = dir_of(&note);
        let dir = run_dir(&project, &doc);
        let matched = if dir.is_dir() {
            git_output(&dir, &["rev-parse", "--show-toplevel"]).as_deref() == Some(top.as_str())
        } else {
            last_segment(&dir.to_string_lossy()) == last_segment(&top)
        };
        if !matched {
            continue;
        }
        if found.is_some() {
            return Err(MedhaError::Usage(format!(
                "several projects claim {top}: pass --project"
            )));
        }
        found = Some(project);
    }
    Ok(found.unwrap_or_else(|| vault.join("medha").join(last_segment(&top))))
}

pub(super) fn project_setting(
    args: &LoopArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Option<String> {
    match args.project.clone() {
        Some(value) => Some(value),
        None => env("MEDHA_PROJECT")
            .map(|value| value.to_string_lossy().into_owned())
            .filter(|value| !value.is_empty()),
    }
}
