use std::io::Write;
use std::path::{Path, PathBuf};

use crate::error::MedhaError;
use crate::lock::{ProcessLiveness, check_pid_liveness};
use crate::paths::{state_dir, state_file};
use crate::verbs::{acceptance_command, command_trust, git_output};

pub(super) struct RunLease {
    path: PathBuf,
}

fn holder_pid(held: &str) -> Option<u32> {
    held.split_whitespace().nth(1)?.parse().ok()
}

impl RunLease {
    pub(super) fn take(project_dir: &Path, now: &str) -> Result<Self, MedhaError> {
        let path = state_file(project_dir, "run.lock");
        std::fs::create_dir_all(state_dir(project_dir)).map_err(|err| {
            MedhaError::Failure(format!("cannot create {}: {err}", path.display()))
        })?;
        for _ in 0..2 {
            let created = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path);
            match created {
                Ok(mut file) => {
                    writeln!(file, "pid {} · since {now}", std::process::id()).map_err(|err| {
                        MedhaError::Failure(format!("cannot write {}: {err}", path.display()))
                    })?;
                    return Ok(Self { path });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    let held = std::fs::read_to_string(&path).unwrap_or_default();
                    let gone = holder_pid(&held)
                        .is_some_and(|pid| check_pid_liveness(pid) == ProcessLiveness::Dead);
                    if !gone {
                        return Err(MedhaError::Refusal(format!(
                            "another medha run holds this project ({}); lease {}",
                            held.trim(),
                            path.display()
                        )));
                    }
                    let _ = std::fs::remove_file(&path);
                }
                Err(err) => {
                    return Err(MedhaError::Failure(format!(
                        "cannot create {}: {err}",
                        path.display()
                    )));
                }
            }
        }
        Err(MedhaError::Refusal(format!(
            "another medha run took the lease {} first",
            path.display()
        )))
    }
}

impl Drop for RunLease {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(super) struct Base {
    pub(super) name: String,
    pub(super) from: String,
    pub(super) ci: bool,
}

pub(super) fn run_base(
    repo: &Path,
    asked: Option<&str>,
    ci: bool,
    no_pr: bool,
) -> Result<Base, MedhaError> {
    crate::verbs::preflight::remote::check(repo, no_pr)?;
    let mut base = resolve_base(repo, asked)?;
    if ci && (no_pr || base.name != crate::verbs::review::ci::protected(repo)?) {
        return Err(MedhaError::Contract(
            "verify: ci requires a pull request against the default branch".to_owned(),
        ));
    }
    base.ci = ci;
    Ok(base)
}

fn default_base(repo: &Path) -> String {
    git_output(
        repo,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .and_then(|head| head.strip_prefix("origin/").map(str::to_owned))
    .filter(|name| !name.is_empty())
    .unwrap_or_else(|| "main".to_owned())
}

pub(super) fn resolve_base(repo: &Path, asked: Option<&str>) -> Result<Base, MedhaError> {
    let name = asked
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map_or_else(|| default_base(repo), str::to_owned);
    let remote = format!("origin/{name}");
    let exists = |reference: &str| {
        git_output(
            repo,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{reference}^{{commit}}"),
            ],
        )
        .is_some()
    };
    let from = if exists(&remote) {
        remote
    } else if exists(&name) {
        name.clone()
    } else {
        return Err(MedhaError::Refusal(format!(
            "the base branch `{name}` exists neither as origin/{name} nor locally; pass --base"
        )));
    };
    Ok(Base {
        name,
        from,
        ci: false,
    })
}

pub(super) fn acceptance_ready(project_dir: &Path) -> Result<bool, MedhaError> {
    if crate::verbs::r#loop::verify_ci(project_dir)? {
        return Ok(true);
    }
    let verify_md = project_dir.join("verify.md");
    let refuse = |why: String| MedhaError::Refusal(format!("{why}: {}", verify_md.display()));
    let text = std::fs::read(&verify_md)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|_| refuse("no verify.md, so every task would end at verify".to_owned()))?;
    if acceptance_command(&text).is_none() {
        return Err(refuse("verify.md has no 'command:' line".to_owned()));
    }
    command_trust(&text)
        .map(|()| false)
        .map_err(|why| refuse(format!("the acceptance command is not trusted ({why})")))
}

pub(super) fn work(
    ctx: &mut super::Ctx,
    pick: &super::select::Pick,
    mode: super::Mode,
) -> (super::Verdict, String) {
    if !ctx.args.no_pr
        && let Some(parent) = pick
            .waiting_for_merge(|trace| crate::verbs::queue::landed_pr(ctx.repo, trace).is_some())
    {
        let why = format!("waiting for {parent} to land on origin/main");
        return (super::Verdict::Skipped(why), String::new());
    }
    super::worker::work(ctx, pick, mode)
}
