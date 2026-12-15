use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::error::MedhaError;
use crate::verbs::VerbOutput;

pub(super) fn curl(url: &str) -> Option<Vec<u8>> {
    let output = Command::new("curl")
        .args(["-fsSL", url])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

pub(super) fn release_name(release: &str) -> String {
    for line in release.lines() {
        let Some((_, rest)) = line.split_once("\"name\":") else {
            continue;
        };
        let Some(title) = rest.trim_start().strip_prefix("\"nightly (") else {
            continue;
        };
        let cut = title.find([')', '"']).unwrap_or(title.len());
        return title.get(..cut).unwrap_or(title).to_owned();
    }
    String::new()
}

pub(super) fn nightly_name(repo: &str) -> String {
    let url = format!("https://api.github.com/repos/{repo}/releases/tags/nightly");
    release_name(&String::from_utf8_lossy(&curl(&url).unwrap_or_default()))
}

pub(super) fn short_sha(name: &str) -> &str {
    name.rsplit('+').next().unwrap_or_default()
}

pub(super) fn manifest_version(manifest: &Path) -> Option<String> {
    let bytes = std::fs::read(manifest).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.get("version")?.as_str().map(str::to_owned)
}

pub(super) fn check_asset(asset: &str, body: &[u8]) -> Result<(), MedhaError> {
    if asset.ends_with(".json") {
        return serde_json::from_slice::<Value>(body)
            .map(|_| ())
            .map_err(|_| MedhaError::Failure(format!("{asset} is not valid JSON")));
    }
    if body
        .windows(5)
        .any(|window| window.eq_ignore_ascii_case(b"<html"))
    {
        return Err(MedhaError::Failure(format!(
            "{asset} looks like an error page"
        )));
    }
    Ok(())
}

pub(super) fn check(vault: &Path, repo: &str) -> VerbOutput {
    let manifest = vault
        .join(".obsidian")
        .join("plugins")
        .join("medha")
        .join("manifest.json");
    let have = manifest_version(&manifest);
    let stdout = format!(
        "vault:  {}\nnightly: {} ({repo})\n",
        have.as_deref().unwrap_or("not installed"),
        short_sha(&nightly_name(repo))
    );
    VerbOutput {
        stdout,
        stderr: String::new(),
        exit_code: u8::from(have.is_none()),
    }
}
