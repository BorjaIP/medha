//! Platform paths for the config file and the lock directory.
//!
//! Plain `std::env` plus `PathBuf`; no `dirs` dependency. The environment is
//! passed in as a lookup function so tests never mutate the process env.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::error::MedhaError;

pub const ENV_CONFIG: &str = "MEDHA_CONFIG";
pub const ENV_LOCK_DIR: &str = "MEDHA_LOCK_DIR";
pub const ENV_VAULTS: &str = "MEDHA_VAULTS";

/// Non-empty value of `name`, like `${NAME:-}` in the scripts.
fn var(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    env(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn missing(name: &str) -> MedhaError {
    MedhaError::Usage(format!("cannot resolve the path: {name} is not set"))
}

/// `MEDHA_CONFIG`, else `${XDG_CONFIG_HOME:-~/.config}/medha/config.md`
/// (`%APPDATA%\medha\config.md` on Windows).
///
/// # Errors
/// [`MedhaError::Usage`] when no base directory can be found.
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

/// `MEDHA_LOCK_DIR`, else `${XDG_STATE_HOME:-~/.local/state}/medha/locks`
/// (`%LOCALAPPDATA%\medha\locks` on Windows).
///
/// # Errors
/// [`MedhaError::Usage`] when no base directory can be found.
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
