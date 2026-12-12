//! The filesystem half: what moves to `archive-legacy/`, the copy, and the refusals.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::MedhaError;
use crate::verbs::{git_output, io_failure};

pub(super) fn names_in(dir: &Path) -> Vec<OsString> {
    let Ok(listing) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<OsString> = listing.flatten().map(|entry| entry.file_name()).collect();
    names.sort();
    names
}

pub(super) fn move_plan(work: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut plan = Vec::new();
    for name in names_in(&work.join("plans")) {
        let path = Path::new("plans").join(name);
        plan.push((path.clone(), path));
    }
    for name in names_in(&work.join("tasks")) {
        let to = if name == "history.md" {
            PathBuf::from("tasks-history.md")
        } else {
            Path::new("tasks").join(&name)
        };
        plan.push((Path::new("tasks").join(&name), to));
    }
    for name in ["REVIEW.md", "GOAL.md", "PROGRESS.md", "checkpoints"] {
        if work.join(name).exists() {
            plan.push((PathBuf::from(name), PathBuf::from(name)));
        }
    }
    plan
}

pub(super) fn inside(src: &Path, dest: &Path) -> bool {
    let Ok(mut probe) = std::path::absolute(dest) else {
        return false;
    };
    loop {
        if let Ok(real) = fs::canonicalize(&probe) {
            return real.starts_with(src);
        }
        if !probe.pop() {
            return false;
        }
    }
}

#[cfg(unix)]
pub(super) fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(from)?, to)
}

#[cfg(not(unix))]
pub(super) fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::copy(from, to).map(drop)
}

pub(super) fn copy_tree(from: &Path, to: &Path) -> Result<(), MedhaError> {
    let listing = fs::read_dir(from).map_err(|err| io_failure(from, &err))?;
    for entry in listing {
        let entry = entry.map_err(|err| io_failure(from, &err))?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type().map_err(|err| io_failure(&source, &err))?;
        if kind.is_dir() {
            fs::create_dir(&target).map_err(|err| io_failure(&target, &err))?;
            copy_tree(&source, &target)?;
        } else if kind.is_symlink() {
            copy_link(&source, &target).map_err(|err| io_failure(&target, &err))?;
        } else {
            fs::copy(&source, &target).map_err(|err| io_failure(&target, &err))?;
        }
    }
    Ok(())
}

pub(super) fn refuse_unsafe_apply(src: &Path, force_ignored: bool) -> Result<(), MedhaError> {
    if git_output(src, &["rev-parse", "--is-inside-work-tree"]).is_none() {
        return Ok(());
    }
    let project = src.join("project.md").to_string_lossy().into_owned();
    if !force_ignored && git_output(src, &["check-ignore", "-q", "--", &project]).is_some() {
        let name = src.file_name().unwrap_or_default().to_string_lossy();
        let parent = src.parent().unwrap_or(src).display();
        return Err(MedhaError::Failure(format!(
            "{} is git-ignored: git cannot show or undo this change and the clean-tree check is vacuous.\n\
             Back it up first with a tarball (e.g. tar czf backup.tar.gz -C \"{parent}\" \"{name}\"), then re-run with --force-ignored.",
            src.display()
        )));
    }
    if git_output(src, &["status", "--porcelain", "--", "."])
        .is_none_or(|status| !status.is_empty())
    {
        return Err(MedhaError::Failure(format!(
            "uncommitted changes in {}; commit or stash them before --apply",
            src.display()
        )));
    }
    Ok(())
}
