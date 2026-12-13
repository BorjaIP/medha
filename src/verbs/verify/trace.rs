use std::path::Path;

use crate::atomic::write_atomic;
use crate::error::MedhaError;
use crate::lock::sha256_hex_32;
use crate::verbs::io_failure;

const HEADING: &str = "## Runs";

pub(super) struct Run<'a> {
    pub(super) ts: &'a str,
    pub(super) slug: &'a str,
    pub(super) command: &'a str,
    pub(super) rc: i32,
    pub(super) seconds: u64,
    pub(super) sha_token: &'a str,
    pub(super) digest: &'a str,
    pub(super) outcome: &'a str,
}

pub(super) fn append(verify_md: &Path, run: &Run) -> Result<(), MedhaError> {
    let text = std::fs::read(verify_md).map_err(|err| io_failure(verify_md, &err))?;
    let updated = with_run(&String::from_utf8_lossy(&text), &line_of(run));
    write_atomic(verify_md, updated.as_bytes())?;
    Ok(())
}

fn line_of(run: &Run) -> String {
    let cmd: String = sha256_hex_32(run.command.as_bytes())
        .chars()
        .take(8)
        .collect();
    format!(
        "- {} · {} · `{}` · cmd:{cmd} · rc {} · {}s · {} · log:{} · {}",
        run.ts, run.slug, run.command, run.rc, run.seconds, run.sha_token, run.digest, run.outcome
    )
}

fn with_run(text: &str, line: &str) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    match lines.iter().position(|l| l.trim_end() == HEADING) {
        Some(at) => {
            let mut end = lines[at + 1..]
                .iter()
                .position(|l| l.starts_with("## "))
                .map_or(lines.len(), |n| at + 1 + n);
            while end > at + 1 && lines[end - 1].trim().is_empty() {
                end -= 1;
            }
            lines.insert(end, line);
        }
        None => {
            if lines.last().is_some_and(|l| !l.is_empty()) {
                lines.push("");
            }
            lines.extend([HEADING, line]);
        }
    }
    lines.join("\n") + "\n"
}
