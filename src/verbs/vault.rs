//! The vault and the projects in it: canonical paths, entries, slugs, repo matching.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;

use super::io_failure;
use super::is_kebab_slug;
use super::process::git_output;

/// A task named on the command line, and the file that holds it.
#[derive(Debug, Clone)]
pub struct Target {
    pub file: PathBuf,
    pub project_dir: PathBuf,
    pub slug: String,
}

/// The directory that holds `file`, `.` for a bare file name.
#[must_use]
pub fn dir_of(file: &Path) -> PathBuf {
    match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// Resolve `<project.md> <slug>` or `<slug> --project <P>`.
///
/// The positional form never reads `config.md`.
///
/// # Errors
/// [`MedhaError::Usage`] for missing or extra arguments, a slug that is not
/// kebab-case, an unlisted vault or a missing file.
pub fn resolve_target(
    vault: Option<&Path>,
    project: Option<&str>,
    positional: [Option<&str>; 2],
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Target, MedhaError> {
    let [first, second] = positional;
    let (file, slug) = match project {
        Some(project) => {
            let (Some(slug), None) = (first, second) else {
                return Err(MedhaError::Usage(
                    "with --project, give only the slug: medha <verb> <slug> --project <project>"
                        .to_owned(),
                ));
            };
            let vault = config::resolve_vault(vault, env)?;
            (config::project_file(&vault, project)?, slug)
        }
        None => {
            let (Some(file), Some(slug)) = (first, second) else {
                return Err(MedhaError::Usage(
                    "usage: medha <verb> <project.md> <slug> (or <slug> --project <project>)"
                        .to_owned(),
                ));
            };
            (PathBuf::from(file), slug)
        }
    };
    if !is_kebab_slug(slug) {
        return Err(MedhaError::Usage(format!(
            "slug must be kebab-case: {slug}"
        )));
    }
    if !file.is_file() {
        return Err(MedhaError::Usage(format!(
            "no such file: {}",
            file.display()
        )));
    }
    Ok(Target {
        project_dir: dir_of(&file),
        file,
        slug: slug.to_owned(),
    })
}

/// A frontmatter scalar of a project note.
#[must_use]
pub fn frontmatter_value<'a>(doc: &'a Document, key: &str) -> Option<&'a str> {
    doc.frontmatter()
        .and_then(|fm| fm.get(key))
        .map(|field| field.value.as_str())
}

/// The project's slug: `project:` in the frontmatter, else the folder name.
#[must_use]
pub fn project_name(doc: &Document, project_dir: &Path) -> String {
    match frontmatter_value(doc, "project").filter(|value| !value.is_empty()) {
        Some(value) => value.to_owned(),
        None => folder_name(project_dir),
    }
}

/// The name of the (canonical) folder.
#[must_use]
pub fn folder_name(dir: &Path) -> String {
    let canonical = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    canonical
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The canonical vault root, the yardstick of every containment check.
fn canonical_vault(vault: &Path) -> Result<PathBuf, MedhaError> {
    std::fs::canonicalize(vault)
        .map_err(|_| MedhaError::Usage(format!("vault not found: {}", vault.display())))
}

/// `file` resolved, refused when it lands outside `base`: a symlink under the
/// vault is not the vault (`tests/hardening-test.sh`).
fn contained(base: &Path, file: &Path) -> Result<PathBuf, MedhaError> {
    let canonical = std::fs::canonicalize(file).map_err(|err| io_failure(file, &err))?;
    if canonical.starts_with(base) {
        Ok(canonical)
    } else {
        Err(MedhaError::Usage(format!(
            "{} resolves outside the vault {}",
            file.display(),
            base.display()
        )))
    }
}

/// `(folder name, project.md)` for every `<vault>/medha/*/project.md`, sorted by
/// folder name. Hidden folders are not projects.
///
/// # Errors
/// [`MedhaError::Usage`] when an entry resolves outside the vault.
pub fn project_entries(vault: &Path) -> Result<Vec<(String, PathBuf)>, MedhaError> {
    let folder = vault.join("medha");
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    let base = canonical_vault(vault)?;
    let listing = std::fs::read_dir(&folder).map_err(|err| io_failure(&folder, &err))?;
    let mut entries = Vec::new();
    for entry in listing {
        let entry = entry.map_err(|err| io_failure(&folder, &err))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let file = entry.path().join("project.md");
        if !file.is_file() {
            continue;
        }
        contained(&base, &file)?;
        entries.push((name, file));
    }
    entries.sort();
    Ok(entries)
}

/// The project's slug: `project:` in the frontmatter, else the folder name.
#[must_use]
pub fn slug_in_vault(doc: &Document, folder: &str) -> String {
    frontmatter_value(doc, "project")
        .filter(|value| !value.is_empty())
        .map_or_else(|| folder.to_owned(), str::to_owned)
}

/// The `project.md` of `project`: the folder of that name, else the project whose
/// frontmatter `project:` says so.
///
/// # Errors
/// [`MedhaError::Usage`] for an unknown project or one that resolves outside the vault.
pub fn find_project_in_vault(vault: &Path, project: &str) -> Result<PathBuf, MedhaError> {
    if is_kebab_slug(project) {
        let direct = vault.join("medha").join(project).join("project.md");
        if direct.is_file() {
            contained(&canonical_vault(vault)?, &direct)?;
            return Ok(direct);
        }
    }
    let mut available = Vec::new();
    for (folder, file) in project_entries(vault)? {
        let doc = Document::read_file(&file)?;
        let slug = slug_in_vault(&doc, &folder);
        if slug == project || folder == project {
            return Ok(file);
        }
        available.push(slug);
    }
    available.sort();
    available.dedup();
    let listed = if available.is_empty() {
        "none".to_owned()
    } else {
        available.join(", ")
    };
    Err(MedhaError::Usage(format!(
        "project '{project}' not found in {} (available: {listed})",
        vault.join("medha").display()
    )))
}

/// `owner/name` as the last two segments of a `repo:` value, lowercase, no `.git`.
fn repo_key(value: &str) -> String {
    let lowered = value.trim().to_lowercase();
    let trimmed = lowered.trim_end_matches('/');
    trimmed.strip_suffix(".git").unwrap_or(trimmed).to_owned()
}

fn last_two(key: &str) -> String {
    let parts: Vec<&str> = key.split('/').collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

/// The project whose frontmatter `repo:` is `repo`: equal, or one is the other's
/// last two segments (a board written before the slug rule may carry a path).
///
/// # Errors
/// [`MedhaError::Usage`] on a symlink escape, plus the codec errors.
pub fn project_for_repo(vault: &Path, repo: &str) -> Result<Option<(String, PathBuf)>, MedhaError> {
    let want = repo_key(repo);
    for (folder, file) in project_entries(vault)? {
        let doc = Document::read_file(&file)?;
        let declared = repo_key(frontmatter_value(&doc, "repo").unwrap_or(""));
        if declared.is_empty() {
            continue;
        }
        let tail = |key: &str| format!("/{}", last_two(key));
        if declared == want || want.ends_with(&tail(&declared)) || declared.ends_with(&tail(&want))
        {
            return Ok(Some((slug_in_vault(&doc, &folder), file)));
        }
    }
    Ok(None)
}

/// The git repository a note's `repo:` names on this machine: a path, or a URL or owner/name
/// whose last segment is found under `$MEDHA_REPOS` (default `~/projects`).
#[must_use]
pub fn resolve_repo_dir(
    note: &Path,
    raw: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if raw.is_empty() {
        return None;
    }
    let home = env("HOME").map(PathBuf::from).unwrap_or_default();
    let dir = if raw.starts_with('/') {
        PathBuf::from(raw)
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else {
        let beside = dir_of(note).join(raw);
        if beside.is_dir() {
            beside
        } else {
            let name = raw.strip_suffix('/').unwrap_or(raw);
            let name = name.strip_suffix(".git").unwrap_or(name);
            let name = name.rsplit('/').next().unwrap_or(name);
            let name = name.rsplit(':').next().unwrap_or(name);
            if name.is_empty() {
                return None;
            }
            let repos = env("MEDHA_REPOS")
                .filter(|value| !value.is_empty())
                .map_or_else(|| home.join("projects"), PathBuf::from);
            repos.join(name)
        }
    };
    git_output(&dir, &["rev-parse", "--git-dir"]).map(|_| dir)
}
