//! Vault root resolution, path normalisation and the lock file names.
//!
//! The lock is named after a SHA-256 of the canonical vault path, written
//! here in plain `std` (FIPS 180-4) so the crate needs no hashing dependency.

use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::error::LockError;
use crate::paths;

const K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

const H0: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

/// Full SHA-256 digest of `input`.
fn sha256(input: &[u8]) -> [u8; 32] {
    let mut state = H0;
    let mut message = input.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    let bit_len = (input.len() as u64).wrapping_mul(8);
    message.extend_from_slice(&bit_len.to_be_bytes());

    for block in message.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (slot, word) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(value);
        }
    }

    let mut out = [0u8; 32];
    for (chunk, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *chunk = word.to_be_bytes();
    }
    out
}

/// The first 16 bytes (128 bits) of the SHA-256 of `input`, as 32 lowercase hex characters.
#[must_use]
pub fn sha256_hex_32(input: &[u8]) -> String {
    let digest = sha256(input);
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        // Writing to a String cannot fail.
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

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
    // `<vault>/medha/<project>/logs` and `/notes` belong to the project above them.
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

/// `<hash>` for a canonical vault root.
pub(crate) fn vault_hash(root: &Path) -> String {
    sha256_hex_32(&hash_input(root))
}

/// The lock directory: the explicit one, else `MEDHA_LOCK_DIR` or the state directory.
pub(crate) fn resolve_lock_dir(
    explicit: Option<&Path>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, LockError> {
    match explicit {
        Some(dir) => Ok(dir.to_path_buf()),
        None => paths::lock_dir(env, cfg!(windows)).map_err(|err| LockError::LockDirUnresolvable {
            reason: err.to_string(),
        }),
    }
}

/// `<lock_dir>/<hash>.lock` for an already resolved vault root.
pub(crate) fn lock_file_for(root: &Path, lock_dir: &Path) -> PathBuf {
    lock_dir.join(format!("{}.lock", vault_hash(root)))
}

/// The lock file for the vault that owns `vault_or_project`. Creates nothing.
///
/// # Errors
/// [`LockError::InvalidPath`] when the path does not resolve,
/// [`LockError::LockDirUnresolvable`] when no state directory can be found.
pub fn lock_path(
    vault_or_project: &Path,
    lock_dir: Option<&Path>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, LockError> {
    let root = resolve_vault_root(vault_or_project)?;
    let dir = resolve_lock_dir(lock_dir, env)?;
    Ok(lock_file_for(&root, &dir))
}

/// `<hash>.holder.json`, next to the lock file.
#[must_use]
pub fn holder_path(lock_path: &Path) -> PathBuf {
    sibling(lock_path, |stem| format!("{stem}.holder.json"))
}

/// `<hash>.lock.excl`, the fallback sentinel, next to the lock file.
#[must_use]
pub fn excl_path(lock_path: &Path) -> PathBuf {
    sibling(lock_path, |stem| format!("{stem}.lock.excl"))
}

fn sibling(lock_path: &Path, name: impl FnOnce(&str) -> String) -> PathBuf {
    let stem = lock_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    lock_path.with_file_name(name(&stem))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(sha256_hex_32(b""), "e3b0c44298fc1c149afbf4c8996fb924");
        assert_eq!(sha256_hex_32(b"abc"), "ba7816bf8f01cfea414140de5dae2223");
        // Two blocks of padding input, the FIPS 180-4 multi-block example.
        assert_eq!(
            sha256_hex_32(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039"
        );
    }

    #[test]
    fn sha256_block_boundaries() {
        // 55, 56 and 64 bytes straddle the padding rules; distinct and stable.
        let a = sha256_hex_32(&[b'a'; 55]);
        let b = sha256_hex_32(&[b'a'; 56]);
        let c = sha256_hex_32(&[b'a'; 64]);
        assert_ne!(a, b);
        assert_ne!(b, c);
        assert_eq!(a.len(), 32);
    }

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
    fn sibling_names() {
        let lock = Path::new("/state/abc.lock");
        assert_eq!(holder_path(lock), Path::new("/state/abc.holder.json"));
        assert_eq!(excl_path(lock), Path::new("/state/abc.lock.excl"));
    }
}
