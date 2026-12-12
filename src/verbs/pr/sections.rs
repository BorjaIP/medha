use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::MedhaError;
use crate::verbs::io_failure;

use super::check::has_content;
use super::usage;

const RUN_URL: &str = "https://github.com/";

fn has_run_url(line: &str) -> bool {
    let clean = |part: &str| !part.is_empty() && !part.contains(char::is_whitespace);
    line.match_indices(RUN_URL).any(|(at, _)| {
        let mut parts = line[at + RUN_URL.len()..].splitn(5, '/');
        matches!(
            (parts.next(), parts.next(), parts.next(), parts.next(), parts.next()),
            (Some(owner), Some(repo), Some("actions"), Some("runs"), Some(id))
                if clean(owner) && clean(repo) && id.starts_with(|c: char| c.is_ascii_digit())
        )
    })
}

pub(super) fn has_evidence(text: &str) -> bool {
    text.lines().any(|line| {
        line.contains("all tests passed") || line.starts_with("ok  ") || has_run_url(line)
    })
}

pub(super) fn read_section(flag: &str, path: &Path) -> Result<String, MedhaError> {
    if !path.is_file() {
        return Err(usage(format!("{flag}: no such file: {}", path.display())));
    }
    let bytes = std::fs::read(path).map_err(|err| io_failure(path, &err))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if !has_content(&text) {
        return Err(usage(format!(
            "{flag} is empty once whitespace and comments are stripped: {}",
            path.display()
        )));
    }
    Ok(text)
}

pub(super) struct TempBody(pub(super) PathBuf);

impl TempBody {
    pub(super) fn create(body: &str) -> Result<Self, MedhaError> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default();
        let path = std::env::temp_dir().join(format!("medha-pr.{}-{nanos}", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path).map_err(|err| io_failure(&path, &err))?;
        let guard = Self(path);
        file.write_all(body.as_bytes())
            .map_err(|err| io_failure(&guard.0, &err))?;
        Ok(guard)
    }
}

impl Drop for TempBody {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
