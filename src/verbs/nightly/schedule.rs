use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::cli::{Cli, NightlyArgs};
use crate::clock::Clock;
use crate::error::MedhaError;
use crate::night::{Days, Night, State};
use crate::paths::state_file;
use crate::verbs::r#loop::{declared_night, find_project};
use crate::verbs::{VerbOutput, stamp};

const NOT_DUE: &str = "no night window declared";

fn not_due(stdout: String, stderr: String) -> VerbOutput {
    VerbOutput {
        stdout,
        stderr,
        exit_code: 7,
    }
}

fn schedule(night: &Night, clock: &dyn Clock) -> String {
    let Some(window) = night.window else {
        return "window: none\n".to_owned();
    };
    let days = night.days.unwrap_or(Days::ALL);
    let next = night.next(clock.now()).map_or_else(
        || "none".to_owned(),
        |at| stamp(&crate::clock::FixedClock(at)),
    );
    format!(
        "window: {}\ndays: {}\nnext: {next}\n",
        window.text(),
        days.names()
    )
}

fn due(night: &Night, clock: &dyn Clock) -> VerbOutput {
    let table = schedule(night, clock);
    match night.state(clock.now()) {
        State::NoWindow => not_due(String::new(), format!("{NOT_DUE}\n")),
        State::Inside => VerbOutput::new(format!("{table}due: inside the window\n"), String::new()),
        State::Outside => not_due(format!("{table}due: outside the window\n"), String::new()),
        State::DayNotAllowed(opened) => not_due(
            format!("{table}due: the window opened on {opened}, a day night-days leaves out\n"),
            String::new(),
        ),
    }
}

fn last_digest(dir: &Path) -> String {
    let native = std::fs::read_dir(dir.join("notes"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            if !name.starts_with("run-") || !name.ends_with(".md") {
                return None;
            }
            let meta = entry.metadata().ok()?;
            meta.is_file()
                .then_some((meta.modified().ok()?, entry.path()))
        })
        .max();
    if let Some((_, path)) = native {
        return path.display().to_string();
    }
    let found = std::fs::read_dir(state_file(dir, "night"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("digest-") && name.ends_with(".md")
        })
        .map(|entry| entry.path())
        .max();
    found.map_or_else(|| "none".to_owned(), |path| path.display().to_string())
}

fn status(night: &Night, dir: &Path, clock: &dyn Clock) -> VerbOutput {
    let lease = match std::fs::read_to_string(state_file(dir, "run.lock")) {
        Ok(holder) => holder.trim().to_owned(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => "none".into(),
        Err(err) => err.to_string(),
    };
    VerbOutput::new(
        format!(
            "{}runner: medha run --preset night\ndigest: {}\nlease: {lease}\n",
            schedule(night, clock),
            last_digest(dir)
        ),
        String::new(),
    )
}

pub fn run(
    cli: &Cli,
    args: &NightlyArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let command = args.first.as_deref().unwrap_or_default();
    if args.print && command != "timer" {
        return Err(MedhaError::Usage("--print belongs to timer".to_owned()));
    }
    if args.second.is_some()
        || args.peer.is_some()
        || args.until.is_some()
        || args.repo.is_some()
        || args.retry.is_some()
    {
        return Err(MedhaError::Usage(
            "due, status and timer take only --project and --print".to_owned(),
        ));
    }
    let selected = args.project.clone().or_else(|| {
        env("MEDHA_PROJECT")
            .map(|value| value.to_string_lossy().into_owned())
            .filter(|value| !value.is_empty())
    });
    let found = find_project(cli, selected.as_deref(), env)?;
    let dir: PathBuf = std::fs::canonicalize(&found).unwrap_or(found);
    let night = declared_night(&dir)?;
    match command {
        "due" => Ok(due(&night, clock)),
        "status" => Ok(status(&night, &dir, clock)),
        _ => super::units::install(cli, args.print, &night, &dir, env),
    }
}
