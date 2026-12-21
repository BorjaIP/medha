use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::cli::SkillsArgs;
use crate::error::MedhaError;
use crate::skills::SKILLS;
use crate::verbs::VerbOutput;
use crate::verbs::harness::installed;

const SCRIPTS_DIR: &str = "~/.config/medha/scripts";

fn names_script(text: &str) -> bool {
    if text.contains(SCRIPTS_DIR) {
        return true;
    }
    ["medha-", "mdn-"].iter().any(|prefix| {
        text.match_indices(prefix).any(|(at, _)| {
            let rest = &text[at + prefix.len()..];
            let stem = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                .unwrap_or(rest.len());
            stem > 0 && rest[stem..].starts_with(".sh")
        })
    })
}

fn default_dirs(env: &dyn Fn(&str) -> Option<OsString>) -> Result<Vec<PathBuf>, MedhaError> {
    let home = env("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| MedhaError::Usage("HOME is not set; pass --dir <DIR>".to_owned()))?;
    Ok(vec![
        home.join(".claude").join("skills"),
        home.join(".hermes").join("skills"),
    ])
}

fn legacy_files(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| {
            std::fs::read(path).is_ok_and(|bytes| names_script(&String::from_utf8_lossy(&bytes)))
        })
        .collect();
    files.sort();
    files
}

fn inspect(dir: &Path, problems: &mut Vec<String>) {
    for (name, body) in SKILLS {
        let folder = dir.join(name);
        let file = folder.join("SKILL.md");
        match std::fs::read(&file) {
            Err(_) => problems.push(format!("missing {}", file.display())),
            Ok(bytes) if bytes != body.as_bytes() => {
                problems.push(format!("stale {}", file.display()));
            }
            Ok(_) => {}
        }
        for path in legacy_files(&folder) {
            problems.push(format!("legacy-script {}", path.display()));
        }
    }
}

fn check(
    args: &SkillsArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let dirs = if args.dir.is_empty() {
        default_dirs(env)?
    } else {
        args.dir.clone()
    };
    let mut problems = Vec::new();
    for dir in &dirs {
        inspect(dir, &mut problems);
    }
    if !installed("medha", env) {
        problems.push("no-medha-on-path".to_owned());
    }
    if problems.is_empty() {
        return Ok(VerbOutput::new(
            format!(
                "ok: {} skills match the embedded copies in {} director{}\n",
                SKILLS.len(),
                dirs.len(),
                if dirs.len() == 1 { "y" } else { "ies" }
            ),
            String::new(),
        ));
    }
    Err(MedhaError::Refusal(problems.join("\n")))
}

pub fn run(
    args: &SkillsArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    match args.command.as_str() {
        "check" => check(args, env),
        other => Err(MedhaError::Usage(format!(
            "unknown skills command: {other} (use `medha skills check`)"
        ))),
    }
}
