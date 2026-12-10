use std::ffi::OsString;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::json;

use crate::cli::Cli;
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::exit;
use crate::ledger::Document;
use crate::lock::{self, LockOptions};
use crate::verbs::start::baseline_timeout;
use crate::verbs::{
    Ran, VerbOutput, dir_of, frontmatter_value, git_output, json_pretty, one_line, project_entries,
    resolve_repo_dir, run_with_timeout, shell, stamp,
};

const ENV_REPO: &str = "MEDHA_REPO";
const ENV_BASELINE: &str = "MEDHA_BASELINE";
const ENV_HOST: &str = "MEDHA_HOST";
const ENV_LOG: &str = "MEDHA_PREFLIGHT_LOG";
const DEFAULT_BASELINE: &str = "bash tests/run.sh";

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
    let raw = env(ENV_REPO)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string_lossy().into_owned())
        .or_else(|| {
            Document::read_file(config_path)
                .ok()
                .and_then(|doc| frontmatter_value(&doc, "repo").map(str::to_owned))
        })
        .unwrap_or_default();
    config::expand_path(&raw, env)
}

fn tree_clean(repo: &Path) -> Result<(), String> {
    match git_output(repo, &["status", "--porcelain", "--untracked-files=normal"]) {
        None => Err(format!("git status failed in {}", repo.display())),
        Some(dirty) if !dirty.is_empty() => Err(format!("{} has changes: {dirty}", repo.display())),
        Some(_) => Ok(()),
    }
}

/// Whether a forge is there to open or merge a pull request: a warning, never a failure.
fn forge_warning() -> Option<&'static str> {
    match Command::new("gh").args(["auth", "status"]).output() {
        Err(_) => Some(
            "no `gh` on PATH: `medha pr` and `land.transport: pr` are unavailable. Use `land.transport: push` or `none`, and have your reviewer write `.medha/review.json`.",
        ),
        Ok(out) if !out.status.success() => Some(
            "`gh` is installed but not authenticated: run `gh auth login` for `medha pr` and `land.transport: pr`.",
        ),
        Ok(_) => None,
    }
}

fn run_command(line: &str, repo: &Path, timeout: Duration) -> Result<(), String> {
    let mut command = shell(line);
    command.current_dir(repo);
    match run_with_timeout(command, timeout, false) {
        Ran::Exited { code: 0, .. } => Ok(()),
        Ran::Exited { code, .. } => Err(format!("'{line}' exited {code}")),
        Ran::TimedOut => Err(format!("'{line}' timed out after {}s", timeout.as_secs())),
        Ran::SpawnFailed => Err(format!("'{line}' could not start")),
    }
}

fn baseline(repo: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> Result<(), String> {
    let line = env(ENV_BASELINE)
        .filter(|value| !value.is_empty())
        .map_or_else(
            || DEFAULT_BASELINE.to_owned(),
            |value| value.to_string_lossy().into_owned(),
        );
    run_command(&line, repo, Duration::from_secs(baseline_timeout(env)))
}

fn config_readable(
    config_path: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), String> {
    match config::read_config(config_path, env) {
        Ok(config) if config.default.is_some() => Ok(()),
        Ok(_) => Err(format!("{} has no vault: line", config_path.display())),
        Err(_) => Err(format!("cannot read {}", config_path.display())),
    }
}

fn last_segment(raw: &str) -> String {
    let text = raw.trim_end_matches('/');
    let text = text.strip_suffix(".git").unwrap_or(text);
    text.rsplit(['/', ':']).next().unwrap_or(text).to_owned()
}

fn project_for(
    vault: &Path,
    repo: &Path,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, String> {
    let base = std::fs::canonicalize(repo).ok();
    let name = base
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut found = Vec::new();
    for (_, file) in project_entries(vault).map_err(|err| err.to_string())? {
        let doc = Document::read_file(&file).map_err(|err| err.to_string())?;
        let declared = frontmatter_value(&doc, "repo").unwrap_or("");
        if declared.is_empty() {
            continue;
        }
        let here =
            resolve_repo_dir(&file, declared, env).and_then(|dir| std::fs::canonicalize(dir).ok());
        let matched = match (&here, &base) {
            (Some(here), Some(base)) => here == base,
            _ => last_segment(declared) == name,
        };
        if matched {
            found.push(dir_of(&file));
        }
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(format!(
            "no project in {}/medha for {}",
            vault.display(),
            repo.display()
        )),
        _ => Err(format!(
            "several projects claim {}: {}",
            repo.display(),
            found
                .iter()
                .map(|dir| dir.display().to_string())
                .collect::<Vec<_>>()
                .join(" ")
        )),
    }
}

fn lock_free(
    project: &Path,
    wait: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), String> {
    let lock = lock::lock_path(project, env).map_err(|err| err.to_string())?;
    let grace = LockOptions::from_env(env, wait)
        .map_err(|err| err.to_string())?
        .grace_secs;
    let exists = std::fs::symlink_metadata(&lock).is_ok();
    if exists && lock::inspect(&lock, grace).is_none() {
        let pid = std::fs::read_to_string(lock.join("pid"))
            .map_or_else(|_| "unknown".to_owned(), |text| text.trim().to_owned());
        return Err(format!("{} is held by pid {pid}", lock.display()));
    }
    Ok(())
}

fn field_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim_start();
        let line = match line.strip_prefix('-') {
            Some(rest) if rest.starts_with([' ', '\t']) => rest.trim_start(),
            _ => line,
        };
        line.strip_prefix(key).map(|value| value.trim().to_owned())
    })
}

fn kpi_command(text: &str) -> Option<String> {
    let raw = field_value(text, "kpi::")?;
    let cut = ["direction::", "blind::"]
        .iter()
        .filter_map(|key| {
            raw.match_indices(key)
                .map(|(at, _)| at)
                .find(|at| *at == 0 || raw[..*at].ends_with([' ', '\t']))
        })
        .min()
        .unwrap_or(raw.len());
    let command = raw[..cut].trim();
    let command = if command.len() >= 2 && command.starts_with('`') && command.ends_with('`') {
        &command[1..command.len() - 1]
    } else {
        command
    };
    (!command.is_empty()).then(|| command.to_owned())
}

fn machine() -> String {
    Command::new("hostname")
        .arg("-s")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}

pub fn run(
    cli: &Cli,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let mut report = Report::new(cli, clock, env);
    let config_path = config::config_file(env)?;
    let repo = repository(&config_path, env);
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

    if let Err(why) = baseline(&repo, env) {
        return Ok(report.fail("baseline green", &why));
    }
    report.pass("baseline green");

    if let Err(why) = config_readable(&config_path, env) {
        return Ok(report.fail("config readable", &why));
    }
    report.pass("config readable");

    let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
    let project = match project_for(&vault, &repo, env) {
        Ok(project) => project,
        Err(why) => return Ok(report.fail("lock free", &why)),
    };
    if let Err(why) = lock_free(&project, cli.wait.as_deref(), env) {
        return Ok(report.fail("lock free", &why));
    }
    report.pass("lock free");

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
    if let Some(message) = forge_warning() {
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
                if let Some(kpi) = kpi_command(&text)
                    && let Err(why) =
                        run_command(&kpi, &repo, Duration::from_secs(baseline_timeout(env)))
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
