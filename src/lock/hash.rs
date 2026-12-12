//! Vault root resolution, path normalisation and the lock file names.
//!
//! The lock is named after the POSIX `cksum` of the canonical vault path, like the
//! shell and the plugin name it. SHA-256 (FIPS 180-4, plain `std`) lives in `sha256`, for
//! `verify`'s log digest.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::error::LockError;
use crate::paths;

mod sha256;

pub use sha256::{sha256_hex, sha256_hex_32};

fn invalid(path: &Path, reason: impl Into<String>) -> LockError {
    LockError::InvalidPath {
        path: path.to_path_buf(),
        reason: reason.into(),
    }
}

/// The vault that owns `path`, canonical.
///
/// A project sits at `<vault>/medha/<project>`, so the last two components
/// decide: `<vault>/medha/atlas`, `<vault>/medha/atlas/project.md` and a file
/// one level down such as `<vault>/medha/atlas/logs/2026-12.md` all resolve to
/// `<vault>`, while a checkout at `.../work/medha` stays itself.
///
/// # Errors
/// [`LockError::InvalidPath`] when `path` is missing or is not a directory
/// (or a file inside one).
pub fn resolve_vault_root(path: &Path) -> Result<PathBuf, LockError> {
    let canonical = std::fs::canonicalize(path).map_err(|err| invalid(path, err.to_string()))?;
    let dir = if canonical.is_file() {
        canonical
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| invalid(path, "a file with no parent directory"))?
    } else {
        canonical
    };
    if !dir.is_dir() {
        return Err(invalid(path, "neither a directory nor a file in one"));
    }
    let is_medha = |path: Option<&Path>| {
        path.is_some_and(|path| path.file_name() == Some(OsStr::new("medha")))
    };
    let project = dir
        .parent()
        .filter(|up| is_medha(up.parent()) && up.join("project.md").is_file())
        .map(Path::to_path_buf);
    let dir = project.unwrap_or(dir);
    let owner = dir.parent().filter(|parent| is_medha(Some(parent)));
    Ok(match owner {
        Some(medha_dir) => medha_dir
            .parent()
            .map_or_else(|| dir.clone(), Path::to_path_buf),
        None => dir,
    })
}

/// Windows spelling of a vault path for hashing: `E:\Documents\PKM\` and
/// `e:/documents/pkm` must name the same lock.
#[must_use]
pub(crate) fn normalize_windows(text: &str) -> String {
    let mut s = text;
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\'
        {
            s = rest;
        }
    }
    let mut out = s.replace('\\', "/");
    while out.len() > 3 && out.ends_with('/') {
        out.pop();
    }
    out.make_ascii_lowercase();
    out
}

/// The bytes that get hashed for a canonical vault root.
fn hash_input(root: &Path) -> Vec<u8> {
    if cfg!(windows) {
        return normalize_windows(&root.to_string_lossy()).into_bytes();
    }
    let mut bytes = root.as_os_str().as_encoded_bytes().to_vec();
    while bytes.len() > 1 && bytes.ends_with(b"/") {
        bytes.pop();
    }
    bytes
}

/// POSIX `cksum`: the CRC the shell and the plugin put in the lock's name.
fn cksum(data: &[u8]) -> u32 {
    let mut crc = 0_u32;
    let mut feed = |byte: u8| {
        crc ^= u32::from(byte) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    };
    data.iter().for_each(|&byte| feed(byte));
    let mut length = data.len();
    while length != 0 {
        feed(length.to_le_bytes()[0]);
        length >>= 8;
    }
    !crc
}

/// The lock directory: `MEDHA_LOCK_DIR`, else the state directory.
pub(crate) fn resolve_lock_dir(
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, LockError> {
    paths::lock_dir(env, cfg!(windows)).map_err(|err| LockError::LockDirUnresolvable {
        reason: err.to_string(),
    })
}

/// `<lock_dir>/<cksum>.lock` for an already resolved vault root.
pub(crate) fn lock_file_for(root: &Path, lock_dir: &Path) -> PathBuf {
    lock_dir.join(format!("{}.lock", cksum(&hash_input(root))))
}

/// The lock directory of the vault that owns `vault_or_project`. Creates nothing.
///
/// # Errors
/// [`LockError::InvalidPath`] when the path does not resolve,
/// [`LockError::LockDirUnresolvable`] when no state directory can be found.
pub fn lock_path(
    vault_or_project: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, LockError> {
    let root = resolve_vault_root(vault_or_project)?;
    Ok(lock_file_for(&root, &resolve_lock_dir(env)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_spellings_collapse() {
        let a = normalize_windows(r"E:\Documents\PKM\");
        assert_eq!(a, "e:/documents/pkm");
        assert_eq!(normalize_windows("e:/documents/pkm"), a);
        assert_eq!(normalize_windows(r"\\?\E:\Documents\PKM"), a);
        assert_eq!(normalize_windows(r"C:\"), "c:/");
        assert_eq!(normalize_windows(r"\\server\share\x"), "//server/share/x");
    }

    #[test]
    fn a_project_file_hashes_to_the_vault_of_its_project() -> std::io::Result<()> {
        let base = std::env::temp_dir().join(format!("medha-hash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let project = base.join("vault/medha/atlas");
        let src = base.join("work/medha/src/lib");
        for dir in [project.join("logs"), project.join("notes"), src.clone()] {
            std::fs::create_dir_all(dir)?;
        }
        for file in [
            project.join("project.md"),
            project.join("logs/2026-12.md"),
            project.join("notes/topic.md"),
            src.join("mod.rs"),
        ] {
            std::fs::write(file, b"")?;
        }
        let root = |path: &Path| resolve_vault_root(path).map_err(std::io::Error::other);

        let vault = root(&base.join("vault"))?;
        assert_eq!(root(&project)?, vault);
        assert_eq!(root(&project.join("logs/2026-12.md"))?, vault);
        assert_eq!(root(&project.join("notes/topic.md"))?, vault);
        assert_eq!(root(&src)?, std::fs::canonicalize(&src)?);
        assert_eq!(root(&src.join("mod.rs"))?, std::fs::canonicalize(&src)?);
        std::fs::remove_dir_all(&base)
    }

    #[test]
    fn cksum_matches_posix() {
        assert_eq!(cksum(b"123456789"), 930_766_865);
        assert_eq!(cksum(b""), 4_294_967_295);
    }
}
