use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cli::RunArgs;
use crate::error::MedhaError;
use crate::lock::{self, LockOptions, ProcessLiveness, check_pid_liveness};
use crate::paths::state_file;
use crate::verbs::{VerbOutput, commit, io_failure, read_snapshot};

use crate::verbs::exec::Spend;

use super::orphan;

#[path = "journal_parse.rs"]
mod parse;
#[path = "journal_resume.rs"]
mod resume;

type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

pub(super) mod agents;

#[derive(Serialize, Deserialize)]
pub(super) struct Journal {
    pub id: String,
    pub started: String,
    created: i64,
    pid: u32,
    repo: PathBuf,
    pub base: String,
    pub tasks: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<super::goal::Spec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel: Option<u8>,
    pub budget: Option<String>,
    pub no_pr: bool,
    #[serde(default)]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default)]
    pub no_digest: bool,
    #[serde(skip)]
    dir: PathBuf,
    #[serde(skip)]
    pub labels: std::collections::BTreeMap<String, String>,
    #[serde(skip)]
    pub workers: Vec<(String, String, String)>,
    #[serde(skip)]
    pub failures: super::failures::Failures,
    #[serde(skip)]
    pub report: String,
    #[serde(skip)]
    drivers: Vec<(String, u32, String)>,
    #[serde(skip)]
    pub spend: Vec<(String, Spend)>,
    #[serde(skip)]
    pub unsafe_drivers: Vec<(String, String)>,
    #[serde(skip)]
    finished: bool,
    #[serde(skip)]
    stopped: String,
}

impl Journal {
    fn path(&self) -> PathBuf {
        state_file(&self.dir, "runs").join(format!("{}.md", self.id))
    }

    pub fn append(&self, line: &str, env: Env<'_>, terminal: bool) -> Result<(), MedhaError> {
        self.append_with(line, env, terminal, LockOptions::from_env(env, None)?)
    }

    fn append_with(
        &self,
        line: &str,
        env: Env<'_>,
        terminal: bool,
        options: LockOptions,
    ) -> Result<(), MedhaError> {
        let _guard = lock::acquire(&self.dir, &options, env, terminal)?;
        let path = self.path();
        let before = read_snapshot(&path)?;
        let after = [before.as_slice(), line.as_bytes()].concat();
        commit(&path, &after, Some(&before))
    }

    pub fn open(
        dir: &Path,
        repo: &Path,
        args: &RunArgs,
        id: &str,
        base: &str,
        now: &str,
        env: Env<'_>,
    ) -> Result<Self, MedhaError> {
        let guard = |width: Option<u8>| {
            let options = LockOptions::from_env(env, None)?;
            let held = lock::acquire_with(dir, &options, env)?;
            if width.unwrap_or(1) > 1 && held.borrowed() {
                return Err(MedhaError::Refusal(
                    "--parallel does not support a lock inherited from medha lock run".into(),
                ));
            }
            Ok(held)
        };
        let pid = std::process::id();
        if args.resume {
            let mut run = Self::candidate(dir, repo, args, env)?;
            if args.parallel.or(run.parallel).unwrap_or(1) > 1 {
                drop(guard(args.parallel.or(run.parallel))?);
            }
            for (slug, pgid, identity) in &run.drivers {
                if run
                    .workers
                    .iter()
                    .any(|w| w.0 == *slug && matches!(w.1.as_str(), "reviewed" | "blocked"))
                {
                    continue;
                }
                if let Err(err) = orphan::cleanup(*pgid, identity, &mut run.report) {
                    run.unsafe_drivers.push((slug.clone(), err.to_string()));
                }
            }
            run.append(&format!("**Runner:** {pid} · {now}\n"), env, false)?;
            run.pid = pid;
            return Ok(run);
        }
        let _guard = guard(args.parallel)?;
        let runs = state_file(dir, "runs");
        fs::create_dir_all(&runs).map_err(|e| io_failure(&runs, &e))?;
        let created = chrono::Utc::now().timestamp_micros();
        let id = if super::recipe::safe_id(id) {
            id.to_owned()
        } else {
            format!("run-{created}-{pid}")
        };
        let run = Self {
            dir: dir.into(),
            id,
            started: now.into(),
            created,
            pid,
            repo: repo.into(),
            base: base.into(),
            tasks: args.tasks.unwrap_or(1),
            goal: super::goal::Spec::new(args),
            parallel: args.parallel.filter(|n| *n > 1),
            budget: args.budget.clone(),
            no_pr: args.no_pr,
            harness: args.harness.clone(),
            preset: args.preset.clone(),
            no_digest: args.no_digest,
            labels: Default::default(),
            workers: Vec::new(),
            failures: super::failures::Failures::default(),
            drivers: Vec::new(),
            report: String::new(),
            unsafe_drivers: Vec::new(),
            spend: Vec::new(),
            finished: false,
            stopped: String::new(),
        };
        let header =
            serde_json::to_string(&run).map_err(|err| MedhaError::Failure(err.to_string()))?;
        let path = run.path();
        let before = if path.exists() {
            let bytes = read_snapshot(&path)?;
            if !std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| Self::parse(dir, text))
                .is_some_and(|old| old.id == run.id && old.finished)
            {
                return Err(MedhaError::Refusal(format!(
                    "run {} already exists and is not finished; use --resume",
                    run.id
                )));
            }
            Some(bytes)
        } else {
            None
        };
        commit(
            &path,
            format!("**Run:** {header}\n").as_bytes(),
            before.as_deref(),
        )?;
        Ok(run)
    }

    pub fn usage(&self, slug: &str, spend: &Spend, env: Env<'_>) -> Result<(), MedhaError> {
        let json = serde_json::to_string(&(slug, spend))
            .map_err(|e| MedhaError::Failure(e.to_string()))?;
        self.append(&format!("**Usage:** {json}\n"), env, false)
    }

    pub fn launches(&self, slug: &str) -> u64 {
        self.drivers.iter().filter(|(s, _, _)| s == slug).count() as u64
    }

    pub fn phase(
        &self,
        slug: &str,
        phase: &str,
        pgid: u32,
        sha: &str,
        now: &str,
        env: Env<'_>,
    ) -> Result<(), MedhaError> {
        let extra = if pgid > 0 {
            let mut identity = format!(" · identity {}", orphan::capture(pgid));
            if !sha.is_empty() {
                identity.push_str(&format!(" · driver {sha}"));
            }
            identity
        } else if phase == "paused" {
            format!(" · quota · wake {sha}")
        } else if !sha.is_empty() {
            format!(" · base {sha}")
        } else {
            String::new()
        };
        self.append(
            &format!("**Worker:** {slug} · {phase} · pgid {pgid} · {now}{extra}\n"),
            env,
            matches!(phase, "reviewed" | "blocked" | "paused"),
        )
    }

    pub fn finish(&self, now: &str, env: Env<'_>, wait: Option<&str>) -> Result<(), MedhaError> {
        let options = LockOptions::from_env(env, wait)?.for_run_finish();
        self.append_with(&format!("**Stop:** {now}\n"), env, false, options)
    }

    fn state(&self) -> &'static str {
        if self.finished {
            "finished"
        } else if check_pid_liveness(self.pid) == ProcessLiveness::Dead {
            "dead"
        } else {
            "running"
        }
    }

    fn list(dir: &Path) -> Result<VerbOutput, MedhaError> {
        let mut text = String::new();
        for run in Self::all(dir)? {
            let phase = run.workers.last().map_or("start", |w| w.1.as_str());
            text.push_str(&format!("{} {} {phase}\n", run.id, run.state()));
        }
        Ok(VerbOutput::new(text, String::new()))
    }

    fn all(dir: &Path) -> Result<Vec<Self>, MedhaError> {
        let path = state_file(dir, "runs");
        let mut runs = Vec::new();
        let files = match fs::read_dir(&path) {
            Ok(files) => files,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(runs),
            Err(e) => return Err(io_failure(&path, &e)),
        };
        for file in files {
            let file = file.map_err(|e| io_failure(&path, &e))?;
            let path = file.path();
            if path.extension().is_none_or(|ext| ext != "md")
                || !file
                    .file_type()
                    .map_err(|e| io_failure(&path, &e))?
                    .is_file()
            {
                continue;
            }
            let text = fs::read_to_string(&path).map_err(|e| io_failure(&path, &e))?;
            let Some(run) = Self::parse(dir, &text).filter(|r| r.path() == path) else {
                return Err(MedhaError::Failure(format!(
                    "invalid run state: {}",
                    path.display()
                )));
            };
            runs.push(run);
        }
        runs.sort_by_key(|r| std::cmp::Reverse(r.created));
        Ok(runs)
    }
}
