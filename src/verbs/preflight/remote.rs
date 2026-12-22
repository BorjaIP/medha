use std::path::Path;
use std::process::{Command, Stdio};

use crate::error::MedhaError;
use crate::verbs::git_output;

fn origin_host(remote: &str) -> Option<&str> {
    let authority = match remote.split_once("://") {
        Some((_, rest)) => rest.split('/').next()?,
        None => {
            let (host, _) = remote.split_once(':')?;
            if host.contains('/') {
                return None;
            }
            host
        }
    };
    let host = authority.rsplit('@').next()?.split(':').next()?;
    (!host.is_empty()).then_some(host)
}

pub(in crate::verbs) fn check(repo: &Path, no_pr: bool) -> Result<(), MedhaError> {
    if !no_pr {
        let remote = git_output(repo, &["remote", "get-url", "origin"]).unwrap_or_default();
        let host = origin_host(&remote).unwrap_or("github.com");
        if !Command::new("gh")
            .current_dir(repo)
            .args(["auth", "status", "--hostname", host])
            .stdin(Stdio::null())
            .output()
            .is_ok_and(|out| out.status.success())
        {
            return Err(MedhaError::Refusal(format!(
                "gh auth status failed for {host}; run gh auth login --hostname {host}"
            )));
        }
    }
    git_output(repo, &["fetch", "origin"])
        .map(|_| ())
        .ok_or_else(|| MedhaError::Refusal("git fetch origin failed".to_owned()))
}
