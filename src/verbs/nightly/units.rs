use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::cli::Cli;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::night::{Days, Night};
use crate::paths;
use crate::verbs::{VerbOutput, run_dir};

const SCRIPT: &str = "integrations/night/run.sh";

pub(super) fn out_dir(project: &Path) -> PathBuf {
    paths::state_file(project, "night")
}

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

fn environment(night: &Night, project: &str, paths: [&Path; 4]) -> Result<String, MedhaError> {
    let [medha, vault, repo, out] = paths;
    let mut pairs = vec![
        ("MEDHA", path_text(medha)?),
        ("VAULT", path_text(vault)?),
        ("PROJECT", project.to_owned()),
        ("REPO", path_text(repo)?),
        ("OUT", path_text(out)?),
    ];
    if let Some(window) = night.window {
        pairs.push(("MAX_MINUTES", window.minutes().to_string()));
    }
    if let Some(tasks) = night.tasks {
        pairs.push(("MAX_TASKS", tasks.to_string()));
    }
    if !night.harness.is_empty() {
        pairs.push((
            "ORDER",
            night.harness.join(",").replace("claude-code", "claude"),
        ));
    }
    Ok(pairs
        .iter()
        .map(|(key, value)| format!("\"{key}={value}\""))
        .collect::<Vec<_>>()
        .join(" "))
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
    let script = repo.join(SCRIPT);
    let name = format!("medha-night-{project}");
    let service = format!(
        "[Unit]\nDescription=medha night loop for {project}\n\n[Service]\nType=oneshot\nEnvironment={}\nExecCondition=\"{}\" nightly due --project {project} --vault \"{}\"\nExecStart=\"{}\"\n",
        environment(night, &project, [&medha, &vault, &repo, &out_dir(dir)])?,
        path_text(&medha)?,
        path_text(&vault)?,
        path_text(&script)?,
    );
    let timer = format!(
        "[Unit]\nDescription=medha night loop for {project}, opens at {}\n\n[Timer]\nOnCalendar={}*-*-* {}:00\nPersistent=false\nUnit={name}.service\n\n[Install]\nWantedBy=timers.target\n",
        window.start.format("%H:%M"),
        weekdays(night.days.unwrap_or(Days::ALL)),
        window.start.format("%H:%M"),
    );
    let warning = if script.is_file() {
        String::new()
    } else {
        format!("medha: warning: {} does not exist\n", script.display())
    };
    if print {
        return Ok(VerbOutput::new(
            format!("==> {name}.service <==\n{service}\n==> {name}.timer <==\n{timer}"),
            warning,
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
    Ok(VerbOutput::new(out, warning))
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
