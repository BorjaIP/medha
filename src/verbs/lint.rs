use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::cli::{Cli, LintArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::loop_contract;
use crate::verbs::{
    VerbOutput, acceptance_command, command_trust, dir_of, frontmatter_value, json_pretty,
    project_entries, resolve_repo_dir, verify::contract,
};
use crate::{anti_vision, taste};

mod board;
mod boundary;
mod dependencies;
mod receipts;
mod report;
mod skill;
mod text;

use board::scan_board;
use report::{Diag, Finding, Kind, file_entries};
use skill::lint_skill;

pub fn run(
    cli: &Cli,
    args: &LintArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    if args.receipts {
        return receipts::run(cli, args, clock, env);
    }
    let files: Vec<PathBuf> = match (args.all, args.files.is_empty()) {
        (true, true) => {
            let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
            project_entries(&vault)?
                .into_iter()
                .map(|(_, file)| file)
                .collect()
        }
        (false, false) => args.files.clone(),
        (true, false) => {
            return Err(MedhaError::Usage(
                "give files or --all, not both".to_owned(),
            ));
        }
        (false, true) => {
            return Err(MedhaError::Usage(
                "usage: medha lint <project.md> [<project.md> ...] | --all".to_owned(),
            ));
        }
    };

    let reports: Vec<(String, Vec<Diag>)> = files
        .iter()
        .map(|file| (file.display().to_string(), lint_file(file, clock, env)))
        .collect();
    let (mut warnings, mut errors) = (0, 0);
    for diag in reports.iter().flat_map(|(_, diags)| diags) {
        match diag.finding.2 {
            Kind::Error => errors += 1,
            Kind::Warning => warnings += 1,
            Kind::Note => {}
        }
    }
    let ok = errors == 0;
    let stdout = if cli.json {
        let entries: Vec<Value> = reports
            .iter()
            .flat_map(|(path, diags)| file_entries(path, diags))
            .collect();
        json_pretty(&json!({"files": entries, "ok": ok}))
    } else {
        let mut text: String = reports
            .iter()
            .flat_map(|(_, diags)| diags)
            .map(|diag| {
                let (line, message, kind) = &diag.finding;
                if *kind == Kind::Note {
                    format!("{}: {message}\n", diag.file)
                } else {
                    format!("{}:{line}: {}{message}\n", diag.file, kind.label())
                }
            })
            .collect();
        if warnings + errors > 0 {
            let verdict = if ok { "ok" } else { "not ok" };
            text.push_str(&format!(
                "{verdict}: {warnings} warning(s), {errors} error(s)\n"
            ));
        }
        text
    };
    Ok(VerbOutput {
        stdout,
        stderr: String::new(),
        exit_code: u8::from(!ok),
    })
}

fn lint_file(path: &Path, clock: &dyn Clock, env: &dyn Fn(&str) -> Option<OsString>) -> Vec<Diag> {
    let shown = path.display().to_string();
    let own = |findings: Vec<Finding>| -> Vec<Diag> {
        findings
            .into_iter()
            .map(|finding| Diag {
                file: shown.clone(),
                finding,
            })
            .collect()
    };
    let Ok(bytes) = std::fs::read(path) else {
        return own(vec![(0, "cannot read file".to_owned(), Kind::Error)]);
    };
    let doc = match Document::from_bytes(&bytes) {
        Ok(doc) => doc,
        Err(err) => return own(vec![(0, err.to_string(), Kind::Error)]),
    };
    let raw = doc.render();
    let lines: Vec<&str> = doc
        .line_index()
        .lines
        .iter()
        .map(|line| line.content.slice(raw))
        .collect();
    if path.file_name().is_some_and(|name| name == "SKILL.md") {
        return own(lint_skill(&lines));
    }

    let mut diags = Vec::new();
    if doc.line_index().mixed_eol {
        let message = "mixed LF and CRLF line endings".to_owned();
        diags.extend(own(vec![(0, message, Kind::Warning)]));
    }
    let dir = dir_of(path);
    let project_md = dir.join("project.md");
    if project_md.is_file() {
        diags.extend(notes_diags(&dir, &project_md));
        diags.extend(approval_diags(&dir));
    }
    let checkable =
        resolve_repo_dir(path, frontmatter_value(&doc, "repo").unwrap_or(""), env).is_some();
    let wants_verify = checkable
        && path.file_name().is_some_and(|name| name == "project.md")
        && !dir.join("verify.md").is_file();

    diags.extend(own(scan_board(
        &lines,
        checkable,
        wants_verify,
        clock.now(),
    )));
    let orphans = doc.span_table().orphaned_blocks.iter();
    diags.extend(own(orphans
        .map(|orphan| (orphan.line_no, orphan.detail(), Kind::Error))
        .collect()));
    diags.extend(own(dependencies::dependencies(&lines)));
    let loop_md = dir.join("loop.md");
    if let Ok(text) = std::fs::read_to_string(&loop_md) {
        let file = loop_md.display().to_string();
        diags.extend(blind_spots(&text).into_iter().map(|(line, message)| Diag {
            file: file.clone(),
            finding: (line, message, Kind::Error),
        }));
        diags.extend(boundary::diags(&text, &file));
    }
    diags
}

fn approval_diags(dir: &Path) -> Vec<Diag> {
    let verify_md = dir.join("verify.md");
    let Ok(text) = std::fs::read_to_string(&verify_md) else {
        return Vec::new();
    };
    let message = if contract::is_legacy(&text) {
        format!(
            "legacy-approval: the command is approved by a declaration ('written-by: me' or 'trusted: true'), not by a hash; run: {}",
            contract::approve_command(dir)
        )
    } else if acceptance_command(&text).is_some() && command_trust(&text).is_err() {
        format!(
            "unapproved-command: medha verify refuses this command; run: {}",
            contract::approve_command(dir)
        )
    } else {
        return Vec::new();
    };
    vec![Diag {
        file: verify_md.display().to_string(),
        finding: (0, message, Kind::Warning),
    }]
}

fn notes_diags(dir: &Path, project_md: &Path) -> Vec<Diag> {
    let shown = if dir == Path::new(".") {
        "project.md".to_owned()
    } else {
        project_md.display().to_string()
    };
    if !dir.join("notes").is_dir() {
        return vec![Diag {
            file: shown,
            finding: (
                0,
                "project folder has no notes/ (one note per subject; see docs/protocol.md section 9)"
                    .to_owned(),
                Kind::Warning,
            ),
        }];
    }
    let mut diags = Vec::new();
    match anti_vision::read(dir) {
        Some(sentences) => {
            let file = anti_vision::path_of(dir).display().to_string();
            diags.extend(anti_vision::problems(&sentences).into_iter().map(
                |(line, message)| Diag {
                    file: file.clone(),
                    finding: (line, message, Kind::Warning),
                },
            ));
        }
        None => diags.push(Diag {
            file: shown.clone(),
            finding: (
                0,
                format!(
                    "project has no notes/{} (three dated sentences naming the bad outcome it avoids)",
                    anti_vision::NAME
                ),
                Kind::Warning,
            ),
        }),
    }
    match taste::read(dir) {
        Some(taste) => {
            let file = taste::path_of(dir).display().to_string();
            diags.extend(taste::problems(&taste).into_iter().map(
                |(line, message)| Diag {
                    file: file.clone(),
                    finding: (line, message, Kind::Warning),
                },
            ));
        }
        None => diags.push(Diag {
            file: shown,
            finding: (
                0,
                format!(
                    "project has no notes/{} (five want: and five never: lines under one bar: sentence)",
                    taste::NAME
                ),
                Kind::Warning,
            ),
        }),
    }
    diags
}

fn blind_spots(text: &str) -> Vec<(usize, String)> {
    let Some(kpi) = loop_contract::declare(text) else {
        return vec![(
            1,
            "no kpi: in the frontmatter (that is where the loop's KPI is declared)".to_owned(),
        )];
    };
    let Some(blind) = kpi.blind else {
        return vec![(
            kpi.line,
            format!(
                "kpi {} has no blind:: line; a KPI with no blind spot is a metric whose cost is invisible",
                kpi.command
            ),
        )];
    };
    let words = blind.words();
    if words < 6 {
        return vec![(
            blind.line,
            format!(
                "kpi {} declares a blind:: of {words} words; a placeholder is not a blind spot",
                kpi.command
            ),
        )];
    }
    Vec::new()
}
