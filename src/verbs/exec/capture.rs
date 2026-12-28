use std::fs::{File, OpenOptions};
use std::hash::BuildHasher;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::error::MedhaError;

const TAIL: u64 = 64 * 1024;

pub(super) fn begin(dir: &Path, slug: &str, opened: &str) -> Result<(PathBuf, u64), MedhaError> {
    let verify_dir = dir.join(".verify");
    std::fs::create_dir_all(&verify_dir).map_err(|err| {
        MedhaError::Usage(format!("cannot create {}: {err}", verify_dir.display()))
    })?;
    let log = verify_dir.join(format!("{slug}.runs.log"));
    let len = OpenOptions::new()
        .append(true)
        .create(true)
        .open(&log)
        .and_then(|mut file| {
            writeln!(file, "--- {opened}")?;
            Ok(file.metadata()?.len())
        })
        .map_err(|err| MedhaError::Usage(format!("cannot write {}: {err}", log.display())))?;
    Ok((log, len))
}

pub(super) fn open(log: &Path, offset: u64, terms: &[String]) -> io::Result<(File, File)> {
    if terms.is_empty() {
        let writer = OpenOptions::new().append(true).open(log)?;
        let mut reader = File::open(log)?;
        reader.seek(SeekFrom::Start(offset))?;
        return Ok((writer, reader));
    }
    let id = std::collections::hash_map::RandomState::new().hash_one(log);
    let path = log.with_file_name(format!(".capture-{id:x}"));
    let mut options = OpenOptions::new();
    options.append(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let writer = options.open(&path)?;
    let reader = File::open(&path);
    std::fs::remove_file(path)?;
    Ok((writer, reader?))
}

pub(super) fn finish(
    log: &Path,
    reader: &mut File,
    terms: &[String],
    failed: bool,
) -> io::Result<bool> {
    if terms.is_empty() {
        return Ok(false);
    }
    let len = reader.metadata()?.len();
    if failed {
        reader.seek(SeekFrom::Start(len.saturating_sub(TAIL)))?;
        let mut tail = Vec::new();
        reader.take(TAIL).read_to_end(&mut tail)?;
        let text = String::from_utf8_lossy(&tail).to_lowercase();
        if terms.iter().any(|term| text.contains(&term.to_lowercase())) {
            return Ok(true);
        }
    }
    reader.seek(SeekFrom::Start(0))?;
    let mut writer = OpenOptions::new().append(true).open(log)?;
    io::copy(&mut reader.take(len), &mut writer)?;
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_64_kib_of_this_launch_can_suppress_its_output() -> io::Result<()> {
        let terms = vec!["[RÉTRY]".to_owned()];
        let dir = std::env::temp_dir();
        let id = std::collections::hash_map::RandomState::new().hash_one(&dir);
        let log = dir.join(format!("medha-quota-{id:x}.log"));
        let previous = "[rétry] prior output\n".as_bytes();
        File::create_new(&log)?.write_all(previous)?;
        let marker = "[réTry]".as_bytes();
        let mut bytes = vec![b'x'; TAIL as usize];
        bytes[..marker.len()].copy_from_slice(marker);
        let (mut driver, mut reader) = open(&log, 0, &terms)?;
        driver.write_all(&bytes)?;
        assert!(finish(&log, &mut reader, &terms, true)?);
        assert_eq!(std::fs::read(&log)?, previous);
        let (mut driver, mut reader) = open(&log, 0, &terms)?;
        bytes.push(b'x');
        driver.write_all(&bytes)?;
        assert!(!finish(&log, &mut reader, &terms, true)?);
        assert_eq!(std::fs::read(&log)?, [previous, &bytes].concat());
        std::fs::remove_file(log)
    }
}
