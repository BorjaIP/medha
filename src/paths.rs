use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::MedhaError;

pub const ENV_CONFIG: &str = "MEDHA_CONFIG";

pub const PROJECT_STATE: &str = ".medha";

#[must_use]
pub fn state_dir(project_dir: &Path) -> PathBuf {
    project_dir.join(PROJECT_STATE)
}

#[must_use]
pub fn state_file(project_dir: &Path, name: &str) -> PathBuf {
    state_dir(project_dir).join(name)
}
pub const ENV_LOCK_DIR: &str = "MEDHA_LOCK_DIR";
pub const ENV_VAULTS: &str = "MEDHA_VAULTS";

fn var(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    env(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn missing(name: &str) -> MedhaError {
    MedhaError::Usage(format!("cannot resolve the path: {name} is not set"))
}

pub fn config_path(
    env: &dyn Fn(&str) -> Option<OsString>,
    windows: bool,
) -> Result<PathBuf, MedhaError> {
    if let Some(path) = var(env, ENV_CONFIG) {
        return Ok(path);
    }
    let base = if windows {
        var(env, "APPDATA").ok_or_else(|| missing("APPDATA"))?
    } else {
        match var(env, "XDG_CONFIG_HOME") {
            Some(dir) => dir,
            None => var(env, "HOME")
                .ok_or_else(|| missing("HOME"))?
                .join(".config"),
        }
    };
    Ok(base.join("medha").join("config.md"))
}

pub fn lock_dir(
    env: &dyn Fn(&str) -> Option<OsString>,
    windows: bool,
) -> Result<PathBuf, MedhaError> {
    if let Some(path) = var(env, ENV_LOCK_DIR) {
        return Ok(path);
    }
    let base = if windows {
        var(env, "LOCALAPPDATA").ok_or_else(|| missing("LOCALAPPDATA"))?
    } else {
        match var(env, "XDG_STATE_HOME") {
            Some(dir) => dir,
            None => var(env, "HOME")
                .ok_or_else(|| missing("HOME"))?
                .join(".local")
                .join("state"),
        }
    };
    Ok(base.join("medha").join("locks"))
}
