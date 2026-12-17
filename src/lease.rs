use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::atomic::write_atomic;
use crate::error::MedhaError;
use crate::lock::{self, LockOptions, ProcessLiveness, check_pid_liveness};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    pub holder: String,
    pub pid: u32,
    pub token: u64,
    pub expires: u64,
}

#[must_use]
pub fn lease_path(project_dir: &Path, slug: &str) -> PathBuf {
    project_dir.join("leases").join(format!("{slug}.md"))
}

fn parse(text: &str) -> Option<Lease> {
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
            .map(str::trim)
    };
    Some(Lease {
        holder: field("holder")?.to_owned(),
        pid: field("pid")?.parse().ok()?,
        token: field("token")?.parse().ok()?,
        expires: field("expires")?.parse().ok()?,
    })
}

fn render(lease: &Lease) -> String {
    format!(
        "holder: {}\npid: {}\ntoken: {}\nexpires: {}\n",
        lease.holder, lease.pid, lease.token, lease.expires
    )
}

fn read(path: &Path) -> Result<Option<Lease>, MedhaError> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text)
            .map(Some)
            .ok_or_else(|| MedhaError::Contract(format!("{} is not a lease", path.display()))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(MedhaError::Failure(format!("{}: {err}", path.display()))),
    }
}

fn store(path: &Path, lease: &Lease) -> Result<(), MedhaError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| MedhaError::Failure(format!("{}: {err}", parent.display())))?;
    }
    write_atomic(path, render(lease).as_bytes())
        .map(|_| ())
        .map_err(|err| MedhaError::Failure(format!("{}: {err}", path.display())))
}

fn reclaimable(lease: &Lease, now: u64) -> bool {
    now >= lease.expires || check_pid_liveness(lease.pid) == ProcessLiveness::Dead
}

pub struct Request<'a> {
    pub project_dir: &'a Path,
    pub slug: &'a str,
    pub holder: &'a str,
    pub pid: u32,
    pub ttl_secs: u64,
    pub now: u64,
    pub options: &'a LockOptions,
}

pub fn claim(req: &Request, env: &dyn Fn(&str) -> Option<OsString>) -> Result<Lease, MedhaError> {
    let _guard = lock::acquire_with(req.project_dir, req.options, env)?;
    let path = lease_path(req.project_dir, req.slug);
    let previous = read(&path)?;
    if let Some(held) = previous.as_ref().filter(|held| !reclaimable(held, req.now)) {
        return Err(MedhaError::Conflict(format!(
            "{} is leased to {} until {}",
            req.slug, held.holder, held.expires
        )));
    }
    let lease = Lease {
        holder: req.holder.to_owned(),
        pid: req.pid,
        token: previous.map_or(1, |old| old.token + 1),
        expires: req.now + req.ttl_secs,
    };
    store(&path, &lease)?;
    Ok(lease)
}

pub fn check(project_dir: &Path, slug: &str, token: u64, now: u64) -> Result<Lease, MedhaError> {
    match read(&lease_path(project_dir, slug))? {
        Some(lease) if lease.token == token && now < lease.expires => Ok(lease),
        _ => Err(MedhaError::Refusal(format!(
            "{slug}: token {token} is not the live lease, the write is refused"
        ))),
    }
}

pub fn renew(
    req: &Request,
    token: u64,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Lease, MedhaError> {
    let _guard = lock::acquire_with(req.project_dir, req.options, env)?;
    let mut lease = check(req.project_dir, req.slug, token, req.now)?;
    lease.expires = req.now + req.ttl_secs;
    store(&lease_path(req.project_dir, req.slug), &lease)?;
    Ok(lease)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lease_round_trips() {
        let lease = Lease {
            holder: "w1".into(),
            pid: 7,
            token: 3,
            expires: 99,
        };
        assert_eq!(parse(&render(&lease)), Some(lease));
        assert_eq!(parse("holder: x\n"), None);
    }
}
