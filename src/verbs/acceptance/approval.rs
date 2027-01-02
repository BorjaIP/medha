use std::ffi::OsString;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use crate::atomic::write_atomic;
use crate::cli::{AcceptanceArgs, Cli};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::lock::{self, LockOptions};
use crate::verbs::verify::contract::{PERSON, canonical, hash, line_value, source_of, with_fields};
use crate::verbs::verify::detect::proposals;
use crate::verbs::verify::{section, stacks};
use crate::verbs::{
    VerbOutput, acceptance_command, folder_name, io_failure, read_snapshot, run_dir, stamp,
};

struct Project {
    file: PathBuf,
    dir: PathBuf,
    name: String,
}

fn project_of(
    cli: &Cli,
    args: &AcceptanceArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Project, MedhaError> {
    let name = match (&args.project, &args.first, &args.second) {
        (Some(name), None, None) | (None, Some(name), None) => name,
        _ => {
            return Err(MedhaError::Usage(
                "usage: medha acceptance <project> --propose | --approve [--command <cmd>]"
                    .to_owned(),
            ));
        }
    };
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let file = config::project_file(&vault, name)?;
    if !file.is_file() {
        return Err(MedhaError::Usage(format!(
            "no such file: {}",
            file.display()
        )));
    }
    let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
    Ok(Project {
        name: folder_name(&dir),
        file,
        dir,
    })
}

fn current(verify_md: &Path) -> Result<String, MedhaError> {
    match std::fs::read(verify_md) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(io_failure(verify_md, &err)),
    }
}

fn nothing(project: &str, also: &[&str]) -> String {
    let found = if also.is_empty() {
        String::new()
    } else {
        format!(
            "\n  also found: {} (no check: services stay out of v1)",
            also.join(", ")
        )
    };
    format!(
        "nothing to propose for {project}: no CI run step in a test job and no Cargo.toml, \
         package.json script, pyproject.toml tool, go.mod or Makefile target.{found}\n  \
         A person types one: medha acceptance {project} --approve --command \"<cmd>\""
    )
}

pub(super) fn propose(
    cli: &Cli,
    args: &AcceptanceArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let project = project_of(cli, args, env)?;
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&project.dir, &options, env)?;
    let verify_md = project.dir.join("verify.md");
    let text = current(&verify_md)?;
    if acceptance_command(&text).is_some() {
        return Err(MedhaError::Conflict(format!(
            "{} already has a command: a proposal never replaces one",
            verify_md.display()
        )));
    }
    if section::has(&text) && line_value(&text, "proposed-by").is_none() {
        return Err(MedhaError::Conflict(format!(
            "{} already has a checks section a person wrote: a proposal never replaces one",
            verify_md.display()
        )));
    }
    let doc = Document::from_bytes(&read_snapshot(&project.file)?)?;
    let dir = run_dir(&project.dir, &doc);
    let found = proposals(&dir);
    let also = stacks::uncheckable(&dir);
    if found.is_empty() {
        return Err(MedhaError::Usage(nothing(&project.name, &also)));
    }
    let mut sources: Vec<&str> = Vec::new();
    for proposal in &found {
        if !sources.contains(&proposal.source.as_str()) {
            sources.push(&proposal.source);
        }
    }
    let by = format!("agent · {}", stamp(clock));
    let body: Vec<String> = found
        .iter()
        .map(|proposal| section::line(&proposal.id, &proposal.command))
        .collect();
    let fields = with_fields(&text, &[("proposed-by", by.as_str())]);
    write_atomic(&verify_md, section::with_section(&fields, &body).as_bytes())?;
    let noun = if found.len() == 1 { "check" } else { "checks" };
    let mut out = format!(
        "{}: proposed {} {noun} from {}\n",
        project.name,
        found.len(),
        sources.join(", ")
    );
    for line in &body {
        out.push_str(&format!("   {line}\n"));
    }
    if !also.is_empty() {
        out.push_str(&format!(
            "   also found: {} (no check: services stay out of v1)\n",
            also.join(", ")
        ));
    }
    out.push_str(&format!(
        "nothing runs them until a person approves them: medha acceptance {} --approve\n",
        project.name
    ));
    Ok(VerbOutput::new(out, String::new()))
}

pub(super) fn approve(
    cli: &Cli,
    args: &AcceptanceArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    if !std::io::stdin().is_terminal() {
        return Err(MedhaError::Untrusted(
            "refusing to approve: stdin is not a terminal.\n  \
             A person approves the acceptance command at a terminal; an agent may only propose one."
                .to_owned(),
        ));
    }
    let project = project_of(cli, args, env)?;
    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(&project.dir, &options, env)?;
    let verify_md = project.dir.join("verify.md");
    let text = current(&verify_md)?;
    let section: Vec<String> = crate::ledger::checks::project_lines(&text)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let (command, source) = match args.command.as_deref().map(str::trim) {
        Some(typed) => (typed.to_owned(), PERSON.to_owned()),
        None => (
            acceptance_command(&text).unwrap_or_default(),
            source_of(&text),
        ),
    };
    if section.is_empty() && (command.is_empty() || command.contains(['\n', '\r'])) {
        return Err(MedhaError::Usage(format!(
            "no one-line command to approve in {}: run medha acceptance {} --propose, or give --command \"<cmd>\"",
            verify_md.display(),
            project.name
        )));
    }
    if section.is_empty() {
        print!(
            "command: {command}\nsource: {source}\napprove it for {}? [y/N] ",
            project.name
        );
    } else {
        print!(
            "checks: {}\napprove them for {}? [y/N] ",
            section.len(),
            project.name
        );
        for item in &section {
            println!("  {item}");
        }
    }
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let read = std::io::stdin().lock().read_line(&mut answer);
    if read.is_err() || !answer.trim().eq_ignore_ascii_case("y") {
        return Err(MedhaError::Failure(
            "not approved; nothing was written".to_owned(),
        ));
    }
    let by = format!("me · {} · tty", stamp(clock));
    let mut staged = text;
    if !command.is_empty() {
        staged = with_fields(
            &staged,
            &[("command", command.as_str()), ("source", source.as_str())],
        );
    }
    let sum = hash(&canonical(&staged));
    let fields = [
        ("command", command.as_str()),
        ("source", source.as_str()),
        ("approved-by", by.as_str()),
        ("approved-sha256", sum.as_str()),
    ];
    let written = if command.is_empty() {
        with_fields(&staged, &fields[2..])
    } else {
        with_fields(&staged, &fields)
    };
    write_atomic(&verify_md, written.as_bytes())?;
    let what = if command.is_empty() {
        format!("{} checks", section.len())
    } else {
        format!("`{command}` ({source})")
    };
    Ok(VerbOutput::new(
        format!("{}: approved {what}\n", project.name),
        String::new(),
    ))
}
