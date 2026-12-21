use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::cli::Cli;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::night::{Days, Night};
use crate::verbs::{VerbOutput, run_dir};

fn escaped(text: &str) -> Result<String, MedhaError> {
    if text
        .chars()
        .any(|c| c.is_control() || matches!(c, '"' | '\\' | '$'))
    {
        return Err(MedhaError::Usage(format!(
            "{text}: a systemd unit cannot carry a quote, a backslash, a dollar or a control character"
        )));
    }
    Ok(text.replace('%', "%%"))
}

fn path_text(path: &Path) -> Result<String, MedhaError> {
    escaped(&path.to_string_lossy())
}

fn weekdays(days: Days) -> String {
    if days.every_day() {
        return String::new();
    }
    let capitals: Vec<String> = days
        .names()
        .split(',')
        .map(|day| format!("{}{}", day[..1].to_uppercase(), &day[1..]))
        .collect();
    format!("{} ", capitals.join(","))
}

pub(super) fn install(
    cli: &Cli,
    print: bool,
    night: &Night,
    dir: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let Some(window) = night.window else {
        return Err(MedhaError::Usage(
            "no night window declared: add night: HH:MM-HH:MM to loop.md first".to_owned(),
        ));
    };
    let project = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| crate::verbs::is_kebab_slug(name))
        .ok_or_else(|| {
            MedhaError::Usage("the project folder is not a kebab-case slug".to_owned())
        })?;
    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let repo = run_dir(dir, &Document::read_file(&dir.join("project.md"))?);
    let medha = std::env::current_exe()
        .map_err(|err| MedhaError::Failure(format!("cannot find the medha binary: {err}")))?;
    let medha = path_text(&medha)?;
    let vault = path_text(&vault)?;
    let repo = path_text(&repo)?;
    let name = format!("medha-night-{project}");
    let service = format!(
        "[Unit]\nDescription=medha night run for {project}\n\n[Service]\nType=oneshot\nWorkingDirectory={repo}\nExecCondition=\"{medha}\" nightly due --project {project} --vault \"{vault}\"\nExecStart=\"{medha}\" run --project {project} --preset night --vault \"{vault}\"\n"
    );
    let timer = format!(
        "[Unit]\nDescription=medha night run for {project}, opens at {}\n\n[Timer]\nOnCalendar={}*-*-* {}:00\nPersistent=false\nUnit={name}.service\n\n[Install]\nWantedBy=timers.target\n",
        window.start.format("%H:%M"),
        weekdays(night.days.unwrap_or(Days::ALL)),
        window.start.format("%H:%M"),
    );
    if print {
        return Ok(VerbOutput::new(
            format!("==> {name}.service <==\n{service}\n==> {name}.timer <==\n{timer}"),
            String::new(),
        ));
    }
    let unit_dir = user_units(env)?;
    std::fs::create_dir_all(&unit_dir)
        .map_err(|err| MedhaError::Failure(format!("{}: {err}", unit_dir.display())))?;
    let mut out = String::new();
    for (file, text) in [
        (format!("{name}.service"), service),
        (format!("{name}.timer"), timer),
    ] {
        let path = unit_dir.join(&file);
        std::fs::write(&path, text)
            .map_err(|err| MedhaError::Failure(format!("{}: {err}", path.display())))?;
        out.push_str(&format!("wrote {}\n", path.display()));
    }
    out.push_str(&format!(
        "systemctl --user daemon-reload\nsystemctl --user enable --now {name}.timer\nsystemctl --user list-timers {name}.timer\n"
    ));
    Ok(VerbOutput::new(out, String::new()))
}

fn user_units(env: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf, MedhaError> {
    let var = |name: &str| {
        env(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let base = match var("XDG_CONFIG_HOME") {
        Some(base) => base,
        None => var("HOME")
            .ok_or_else(|| MedhaError::Usage("HOME is not set".to_owned()))?
            .join(".config"),
    };
    Ok(base.join("systemd").join("user"))
}
