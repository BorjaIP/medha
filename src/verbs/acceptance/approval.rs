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
use crate::verbs::verify::contract::{PERSON, hash, source_of, with_fields};
use crate::verbs::verify::detect::candidates;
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
    let doc = Document::from_bytes(&read_snapshot(&project.file)?)?;
    let found = candidates(&run_dir(&project.dir, &doc));
    let Some(first) = found.first() else {
        return Err(MedhaError::Usage(format!(
            "nothing to propose for {}: no CI test job, Makefile test target, Cargo.toml, package.json test script or pytest config.\n  \
             A person types one: medha acceptance {} --approve --command \"<cmd>\"",
            project.name, project.name
        )));
    };
    let by = format!("agent · {}", stamp(clock));
    let fields = [
        ("command", first.command.as_str()),
        ("source", first.source.as_str()),
        ("proposed-by", by.as_str()),
    ];
    write_atomic(&verify_md, with_fields(&text, &fields).as_bytes())?;
    let mut out = format!(
        "{}: proposed `{}` ({})\n",
        project.name, first.command, first.source
    );
    for other in &found[1..] {
        out.push_str(&format!(
            "   also found: `{}` ({})\n",
            other.command, other.source
        ));
    }
    out.push_str(&format!(
        "nothing runs it until a person approves it: medha acceptance {} --approve\n",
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
    let (command, source) = match args.command.as_deref().map(str::trim) {
        Some(typed) => (typed.to_owned(), PERSON.to_owned()),
        None => (
            acceptance_command(&text).unwrap_or_default(),
            source_of(&text),
        ),
    };
    if command.is_empty() || command.contains(['\n', '\r']) {
        return Err(MedhaError::Usage(format!(
            "no one-line command to approve in {}: run medha acceptance {} --propose, or give --command \"<cmd>\"",
            verify_md.display(),
            project.name
        )));
    }
    print!(
        "command: {command}\nsource: {source}\napprove it for {}? [y/N] ",
        project.name
    );
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let read = std::io::stdin().lock().read_line(&mut answer);
    if read.is_err() || !answer.trim().eq_ignore_ascii_case("y") {
        return Err(MedhaError::Failure(
            "not approved; nothing was written".to_owned(),
        ));
    }
    let by = format!("me · {} · tty", stamp(clock));
    let sum = hash(&command, &source);
    let fields = [
        ("command", command.as_str()),
        ("source", source.as_str()),
        ("approved-by", by.as_str()),
        ("approved-sha256", sum.as_str()),
    ];
    write_atomic(&verify_md, with_fields(&text, &fields).as_bytes())?;
    Ok(VerbOutput::new(
        format!("{}: approved `{command}` ({source})\n", project.name),
        String::new(),
    ))
}
