use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::cli::{AuditArgs, Cli};
use crate::config;
use crate::error::MedhaError;
use crate::verbs::done::hexes_of;
use crate::verbs::{VerbOutput, git_output, json_pretty, project_entries, read_snapshot};

struct Row {
    short: String,
    verdict: &'static str,
    via: String,
    subject: String,
}

fn receipts(vault: &Path) -> Result<BTreeSet<String>, MedhaError> {
    let mut hexes = BTreeSet::new();
    for (_, project) in project_entries(vault)? {
        let text = String::from_utf8_lossy(&read_snapshot(&project)?).into_owned();
        for line in text
            .lines()
            .filter(|line| line.trim_start().starts_with("**Trace:**"))
        {
            hexes.extend(hexes_of(line).into_iter().map(str::to_owned));
        }
        let Some(dir) = project.parent() else {
            continue;
        };
        let Ok(logs) = std::fs::read_dir(dir.join("logs")) else {
            continue;
        };
        for log in logs.flatten() {
            let path = log.path();
            if path.extension().is_some_and(|ext| ext == "md")
                && let Ok(bytes) = std::fs::read(&path)
            {
                hexes.extend(
                    hexes_of(&String::from_utf8_lossy(&bytes))
                        .into_iter()
                        .map(str::to_owned),
                );
            }
        }
    }
    Ok(hexes)
}

fn trailer(repo: &Path, sha: &str) -> String {
    git_output(
        repo,
        &[
            "log",
            "-1",
            "--format=%(trailers:key=Medha-Task,valueonly)",
            sha,
        ],
    )
    .unwrap_or_default()
    .chars()
    .filter(|c| !c.is_whitespace())
    .collect()
}

pub fn run(
    cli: &Cli,
    args: &AuditArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let repo = match &args.repo {
        Some(repo) => repo.clone(),
        None => git_output(Path::new("."), &["rev-parse", "--show-toplevel"])
            .map(PathBuf::from)
            .ok_or_else(|| MedhaError::Usage("not in a git repository; pass --repo".to_owned()))?,
    };
    if git_output(&repo, &["rev-parse", "--git-dir"]).is_none() {
        return Err(MedhaError::Usage(format!(
            "not a git repository: {}",
            repo.display()
        )));
    }
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let ledger = receipts(&vault)?;
    let since = args.since.as_str();
    let log = git_output(
        &repo,
        &["log", &format!("--since={since}"), "--format=%H%x09%s"],
    )
    .unwrap_or_default();

    let mut rows = Vec::new();
    let mut missing = 0;
    for line in log.lines().filter(|line| !line.is_empty()) {
        let (full, subject) = line.split_once('\t').unwrap_or((line, ""));
        let short = full.get(..7).unwrap_or(full);
        let trailer = trailer(&repo, full);
        let (verdict, via) = if !trailer.is_empty() {
            ("ok", format!("trailer:{trailer}"))
        } else if ledger.contains(short) || ledger.contains(full) {
            ("ok", "trace".to_owned())
        } else {
            missing += 1;
            ("UNLEDGERED", "-".to_owned())
        };
        rows.push(Row {
            short: short.to_owned(),
            verdict,
            via,
            subject: subject.to_owned(),
        });
    }
    let total = rows.len();
    let stdout = if cli.json {
        let commits: Vec<_> = rows
            .iter()
            .map(|row| {
                json!({
                    "sha": row.short,
                    "verdict": row.verdict,
                    "via": row.via,
                    "subject": row.subject,
                })
            })
            .collect();
        json_pretty(&json!({"total": total, "unledgered": missing, "commits": commits}))
    } else {
        let mut text = String::new();
        for row in &rows {
            let label = if row.verdict == "UNLEDGERED" {
                "NO TASK"
            } else {
                row.via.as_str()
            };
            text.push_str(&format!("{:<9} {:<11} {}\n", row.short, label, row.subject));
        }
        text.push_str(&format!(
            "\n{total} commit(s) since {since}, {missing} with no task claiming them\n"
        ));
        text
    };
    let stderr = if total == 0 {
        "no commits in range\n".to_owned()
    } else {
        String::new()
    };
    Ok(VerbOutput {
        stdout,
        stderr,
        exit_code: u8::from(missing > 0 && args.strict),
    })
}
