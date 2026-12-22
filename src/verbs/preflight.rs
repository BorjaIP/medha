use std::ffi::OsString;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use crate::cli::Cli;
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::exit;
use crate::loop_contract;
use crate::verbs::start::baseline_timeout;
use crate::verbs::{VerbOutput, field_value, json_pretty, one_line, stamp};

mod checks;
mod project;
pub(super) mod remote;

use checks::{
    baseline, config_readable, failed_round, forge_warning, lock_free, machine, run_command,
    tree_clean,
};
use project::project_for;

const ENV_REPO: &str = "MEDHA_REPO";
const ENV_HOST: &str = "MEDHA_HOST";
const ENV_LOG: &str = "MEDHA_PREFLIGHT_LOG";

struct Report {
    json: bool,
    now: String,
    log: PathBuf,
    checks: Vec<(&'static str, bool, String)>,
    warnings: Vec<String>,
    stdout: String,
    stderr: String,
}

impl Report {
    fn new(cli: &Cli, clock: &dyn Clock, env: &dyn Fn(&str) -> Option<OsString>) -> Self {
        Self {
            json: cli.json,
            now: stamp(clock),
            log: log_path(env),
            checks: Vec::new(),
            warnings: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
        }
    }

    fn log(&mut self, line: &str) {
        let path = self.log.clone();
        let made = match path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => std::fs::create_dir_all(dir),
            _ => Ok(()),
        };
        let written = made
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
            })
            .and_then(|mut file| writeln!(file, "{} {line}", self.now));
        if written.is_err() {
            self.stderr.push_str(&format!(
                "medha: warning: cannot write {}\n",
                path.display()
            ));
        }
    }

    fn pass(&mut self, name: &'static str) {
        self.checks.push((name, true, String::new()));
        if !self.json {
            self.stdout.push_str(&format!("ok {name}\n"));
        }
    }

    fn warn(&mut self, message: &str) {
        self.warnings.push(message.to_owned());
        self.stderr.push_str(&format!("warning: {message}\n"));
    }

    fn fail(mut self, name: &'static str, why: &str) -> VerbOutput {
        let why = one_line(why, false);
        self.checks.push((name, false, why.clone()));
        if !self.json {
            self.stdout.push_str(&format!("fail {name}: {why}\n"));
        }
        self.log(&format!("fail {name}: {why}"));
        self.done()
    }

    fn done(mut self) -> VerbOutput {
        let ok = self.checks.iter().all(|(_, passed, _)| *passed);
        if self.json {
            let checks: Vec<serde_json::Value> = self
                .checks
                .iter()
                .map(|(name, passed, why)| json!({"check": name, "ok": passed, "why": why}))
                .collect();
            self.stdout = json_pretty(&json!({
                "checks": checks,
                "warnings": self.warnings,
                "verdict": if ok { "pass" } else { "fail" },
            }));
        }
        VerbOutput {
            stdout: self.stdout,
            stderr: self.stderr,
            exit_code: if ok { 0 } else { exit::BUDGET as u8 },
        }
    }
}

fn log_path(env: &dyn Fn(&str) -> Option<OsString>) -> PathBuf {
    if let Some(path) = env(ENV_LOG).filter(|value| !value.is_empty()) {
        return PathBuf::from(path);
    }
    let base = env("XDG_STATE_HOME")
        .filter(|value| !value.is_empty())
        .map_or_else(
            || {
                env("HOME").map_or_else(PathBuf::new, |home| {
                    PathBuf::from(home).join(".local").join("state")
                })
            },
            PathBuf::from,
        );
    base.join("medha").join("preflight.log")
}

fn repository(config_path: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> PathBuf {
    env(ENV_REPO)
        .filter(|value| !value.is_empty())
        .map(|value| config::expand_path(&value.to_string_lossy(), env))
        .or_else(|| config::read_config(config_path, env).ok()?.repo)
        .unwrap_or_default()
}

pub fn run(
    cli: &Cli,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    check(cli, clock, env, None, false)
}

pub(super) fn check(
    cli: &Cli,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
    run_repo: Option<&Path>,
    ci: bool,
) -> Result<VerbOutput, MedhaError> {
    let mut report = Report::new(cli, clock, env);
    let config_path = config::config_file(env)?;
    let repo = run_repo.map_or_else(|| repository(&config_path, env), Path::to_owned);
    if repo.as_os_str().is_empty() {
        return Ok(report.fail(
            "tree clean",
            &format!(
                "no repository: set MEDHA_REPO or 'repo:' in {}",
                config_path.display()
            ),
        ));
    }

    if let Err(why) = tree_clean(&repo) {
        return Ok(report.fail("tree clean", &why));
    }
    report.pass("tree clean");

    if !ci {
        if let Err(why) = baseline(&repo, env) {
            return Ok(report.fail("baseline green", &why));
        }
        report.pass("baseline green");
    }

    if let Err(why) = config_readable(&config_path, env) {
        return Ok(report.fail("config readable", &why));
    }
    report.pass("config readable");

    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let project = match project_for(&vault, &repo, env) {
        Ok(project) => project,
        Err(why) => return Ok(report.fail("lock free", &why)),
    };
    if let Err(why) = lock_free(&project, cli.wait.as_deref(), env, run_repo.is_some()) {
        return Ok(report.fail("lock free", &why));
    }
    report.pass("lock free");

    if let Some(failed) = failed_round(&project) {
        return Ok(report.fail("round green", &failed));
    }

    let note = project.join("project.md");
    match std::fs::read_to_string(&note) {
        Err(_) => {
            return Ok(report.fail("host matches", &format!("cannot read {}", note.display())));
        }
        Ok(text) => {
            if let Some(wanted) = field_value(&text, "host::") {
                let actual = machine();
                let declared = env(ENV_HOST)
                    .map(|value| value.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if wanted != actual && wanted != declared {
                    let shown = if declared.is_empty() {
                        if actual.is_empty() {
                            "unknown".to_owned()
                        } else {
                            actual
                        }
                    } else {
                        declared
                    };
                    return Ok(report.fail(
                        "host matches",
                        &format!("{} wants {wanted}, this is {shown}", note.display()),
                    ));
                }
            } else {
                report.warn(&format!("no host:: in {}", note.display()));
            }
        }
    }
    report.pass("host matches");
    if run_repo.is_none()
        && let Some(message) = forge_warning()
    {
        report.warn(message);
    }

    let loop_md = project.join("loop.md");
    if loop_md.exists() {
        match std::fs::read_to_string(&loop_md) {
            Err(_) => {
                return Ok(
                    report.fail("KPI command", &format!("cannot read {}", loop_md.display()))
                );
            }
            Ok(text) => {
                if let Some(kpi) = loop_contract::declare(&text)
                    && let Err(why) = run_command(
                        &kpi.command,
                        &repo,
                        Duration::from_secs(baseline_timeout(env)),
                    )
                {
                    return Ok(report.fail("KPI command", &why));
                }
            }
        }
    }
    report.pass("KPI command");

    report.log(&format!("pass all checks for {}", repo.display()));
    Ok(report.done())
}
