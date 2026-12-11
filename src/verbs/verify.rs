//! `medha verify`: run the acceptance command a person wrote and stamp the outcome.
//!
//! The command is not an argument: it is the first
//! `command:` of the `verify.md` beside the project note, so an agent can ask for a
//! verification and cannot choose what it means. It runs **outside** the vault lock, its
//! output goes to a file of its own, and the lock is taken only to publish
//! `.verify/<slug>.log` and rewrite the **Run:** line.

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::atomic::write_atomic;
use crate::cli::{Cli, VerifyArgs};
use crate::clock::Clock;
use crate::config;
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document, TaskBlock};
use crate::lock::{self, LockOptions, sha256_hex_32};
use crate::verbs::{
    POLL, VerbOutput, acceptance_command, command_trust, commit, field_of, git_output, io_failure,
    json_pretty, kill_tree, project_name, read_snapshot, resolve_target, run_dir, shell, stamp,
};

const ENV_TIMEOUT: &str = "MEDHA_VERIFY_TIMEOUT";
const DEFAULT_TIMEOUT_SECS: u64 = 1800;
/// What `timeout` exits with when it kills the command.
const TIMED_OUT: i32 = 124;
/// The checkout the latest run of this task was started in, else `repo`. A worktree run judged
/// in the project checkout would bless the wrong tree.
fn checkout_of(
    task: &TaskBlock,
    repo: PathBuf,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, MedhaError> {
    let Some(named) = task.last_block(&BlockKind::Run).and_then(|run| {
        run.value
            .split('\u{b7}')
            .find_map(|part| part.trim().strip_prefix("checkout:"))
    }) else {
        return Ok(repo);
    };
    let path = PathBuf::from(named.trim());
    let refuse = |why: &str| {
        Err(MedhaError::Refusal(format!(
            "refusing: checkout '{}' {why}",
            path.display()
        )))
    };
    let Some(real) = std::fs::canonicalize(&path)
        .ok()
        .filter(|_| path.is_absolute())
    else {
        return refuse("is not an absolute path that exists");
    };
    if git_output(&path, &["rev-parse", "--is-inside-work-tree"]).as_deref() != Some("true") {
        return refuse("is not a git work tree");
    }
    let inside = git_output(&repo, &["rev-parse", "--show-toplevel"])
        .and_then(|root| std::fs::canonicalize(root).ok())
        .is_some_and(|root| real.starts_with(root));
    if !inside && !registered_worktree(&repo, &real) && !config::read_land(env)?.allow_outside {
        return refuse(
            "is outside the repository root, is not a worktree of it, and land.allow_outside is not true",
        );
    }
    Ok(path)
}

/// A worktree this repository registered is a checkout it chose, wherever it lives on disk.
fn registered_worktree(repo: &Path, real: &Path) -> bool {
    git_output(repo, &["worktree", "list", "--porcelain"]).is_some_and(|list| {
        list.lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .filter_map(|path| std::fs::canonicalize(path).ok())
            .any(|path| path == real)
    })
}

/// The empty tree of a SHA-1 repository: the first commit's change is the whole tree.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbf2158";

/// Whether `path` is matched by `glob`: `*` stays inside a path segment, `**` crosses them.
pub(crate) fn glob_matches(glob: &[u8], path: &[u8]) -> bool {
    match glob.split_first() {
        None => path.is_empty(),
        Some((b'*', rest)) => {
            let (deep, rest) = match rest.split_first() {
                Some((b'*', after)) => (true, after),
                _ => (false, rest),
            };
            (0..=path.len())
                .take_while(|&n| deep || n == 0 || path[n - 1] != b'/')
                .any(|n| glob_matches(rest, &path[n..]))
        }
        Some((b'?', rest)) => path
            .split_first()
            .is_some_and(|(c, tail)| *c != b'/' && glob_matches(rest, tail)),
        Some((c, rest)) => path
            .split_first()
            .is_some_and(|(p, tail)| p == c && glob_matches(rest, tail)),
    }
}

/// Files changed in the working tree, tracked or not, sorted and unique.
fn changed_files(dir: &Path) -> Vec<String> {
    let mut files: Vec<String> = [
        &["-c", "core.quotepath=off", "diff", "--name-only", "HEAD"][..],
        &[
            "-c",
            "core.quotepath=off",
            "ls-files",
            "--others",
            "--exclude-standard",
        ],
    ]
    .iter()
    .filter_map(|args| git_output(dir, args))
    .flat_map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
    .filter(|line| !line.is_empty())
    .collect();
    files.sort();
    files.dedup();
    files
}

/// `diff:+A/-D,Nf` from `git diff --shortstat`, which words it ` 2 files changed, 3 insertions(+)`.
fn diff_token(shortstat: &str) -> String {
    let words: Vec<&str> = shortstat.split_whitespace().collect();
    let count = |prefix: &str| {
        words
            .windows(2)
            .find(|pair| pair[1].starts_with(prefix))
            .and_then(|pair| pair[0].parse::<u64>().ok())
            .unwrap_or(0)
    };
    format!(
        "diff:+{}/-{},{}f",
        count("insertion"),
        count("deletion"),
        count("file")
    )
}

/// What was judged: `sha:<short>` and the size of the change, or `sha:none`.
fn judged(dir: &Path) -> (String, Option<String>) {
    let Some(short) = git_output(dir, &["rev-parse", "--short", "HEAD"]).filter(|s| !s.is_empty())
    else {
        return ("sha:none".to_owned(), None);
    };
    let shortstat = git_output(dir, &["diff", "--shortstat", "origin/main...HEAD"])
        .or_else(|| git_output(dir, &["diff", "--shortstat", "HEAD~1..HEAD"]))
        .or_else(|| git_output(dir, &["diff", "--shortstat", EMPTY_TREE, "HEAD"]))
        .unwrap_or_default();
    let dirty = git_output(dir, &["status", "--porcelain"]).is_some_and(|out| !out.is_empty());
    let diff = format!(
        "{}{}",
        diff_token(&shortstat),
        if dirty { "+dirty" } else { "" }
    );
    (format!("sha:{short}"), Some(diff))
}

/// The Run line without an earlier verification: its outcome, `sha:`, `diff:`, the
/// confidence and the boundary.
pub(crate) fn without_receipt(run: &str) -> String {
    run.split(" · ")
        .filter(|part| {
            !(part.starts_with("outcome ")
                || part.starts_with("sha:")
                || part.starts_with("diff:")
                || part.starts_with("confidence ")
                || part.starts_with("boundary:"))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// What a verification appends: `sha:`, `diff:`, `confidence N`, then the files that
/// broke `touch::`. The confidence sits between the diff and the boundary, so a reader
/// sees what was judged before the number and what it cost after it.
pub(crate) fn receipt_of(
    sha_token: &str,
    diff: Option<&str>,
    confidence: u8,
    offending: &[String],
) -> String {
    let mut receipt = format!(" · {sha_token}");
    if let Some(diff) = diff {
        receipt.push_str(&format!(" · {diff}"));
    }
    receipt.push_str(&format!(" · confidence {confidence}"));
    if !offending.is_empty() {
        let boundary = offending
            .iter()
            .map(|path| format!(" {path}"))
            .collect::<String>();
        receipt.push_str(&format!(" · boundary:{boundary}"));
    }
    receipt
}

fn timeout_secs(env: &dyn Fn(&str) -> Option<OsString>) -> u64 {
    env(ENV_TIMEOUT)
        .and_then(|value| value.into_string().ok())
        .and_then(|text| text.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .unwrap_or(DEFAULT_TIMEOUT_SECS)
}

/// Run `line` in `dir` with both streams going to `log`, so their order is the command's own.
fn run_command(line: &str, dir: &Path, log: File, secs: u64) -> Result<i32, MedhaError> {
    let mut command = shell(line);
    command
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            log.try_clone()
                .map_err(|err| MedhaError::Failure(err.to_string()))?,
        ))
        .stderr(Stdio::from(log));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|err| {
        MedhaError::Failure(format!("cannot start the acceptance command: {err}"))
    })?;
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.code().unwrap_or(1)),
            Ok(None) if lock::is_interrupted() => {
                kill_tree(&mut child);
                return Err(MedhaError::Interrupted("interrupted".to_owned()));
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            Ok(None) | Err(_) => {
                kill_tree(&mut child);
                return Ok(TIMED_OUT);
            }
        }
    }
}

/// # Errors
/// The [`MedhaError`] of whichever contract the call broke.
#[allow(clippy::too_many_lines)]
pub fn run(
    cli: &Cli,
    args: &VerifyArgs,
    clock: &dyn Clock,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let target = resolve_target(
        cli.vault.as_deref(),
        args.project.as_deref(),
        [args.first.as_deref(), args.second.as_deref()],
        env,
    )?;
    let (file, slug, project_dir) = (&target.file, &target.slug, &target.project_dir);
    let verify_md = project_dir.join("verify.md");
    if !verify_md.is_file() {
        return Err(MedhaError::Usage(format!(
            "no {}: the acceptance command is written by a person, not passed by the caller",
            verify_md.display()
        )));
    }
    let text = std::fs::read(&verify_md).map_err(|err| io_failure(&verify_md, &err))?;
    let text = String::from_utf8_lossy(&text);
    let Some(command_line) = acceptance_command(&text) else {
        return Err(MedhaError::Usage(format!(
            "{} has no 'command:' line",
            verify_md.display()
        )));
    };
    if let Err(why) = command_trust(&text) {
        return Err(MedhaError::Untrusted(format!(
            "refusing to verify {slug}: {why}.\n  \
             A person writes the acceptance command; an agent may ask for verification, \
             not choose what it means.\n  \
             The file is {}",
            verify_md.display()
        )));
    }

    let doc = Document::from_bytes(&read_snapshot(file)?)?;
    let task = doc.find_task(slug)?.ok_or_else(|| {
        MedhaError::Failure(format!("task {slug} not found in {}", file.display()))
    })?;
    // A harvested transcript is another model's words: a verdict stamped on a trace that
    // cites one turns testimony into evidence.
    if task
        .blocks_of(&BlockKind::Trace)
        .any(|block| block.value.contains("sessions/"))
    {
        return Err(MedhaError::ReviewCap(format!(
            "refusing to verify {slug}: its **Trace:** points into sessions/.\n  \
             A harvested transcript is testimony, not evidence. Trace the commit."
        )));
    }
    match task.status() {
        None => {
            return Err(MedhaError::Contract(format!(
                "{slug} has no status:: field in {}",
                file.display()
            )));
        }
        Some("done") => {
            return Err(MedhaError::Conflict(format!(
                "{slug} is already done; refusing to re-verify"
            )));
        }
        Some("backlog") => {
            return Err(MedhaError::Refusal(format!(
                "{slug} is in backlog; start it first"
            )));
        }
        Some(_) => {}
    }
    let touch = field_of(task, "touch").to_owned();
    let dir = checkout_of(task, run_dir(project_dir, &doc), env)?;
    if !dir.is_dir() {
        return Err(MedhaError::Usage(format!(
            "run directory does not exist: {}",
            dir.display()
        )));
    }

    if args.dry_run {
        let stdout = if cli.json {
            json_pretty(&json!({
                "command": command_line,
                "dry_run": true,
                "run_dir": dir.display().to_string(),
                "slug": slug,
            }))
        } else {
            format!("would run in {}:\n  {command_line}\n", dir.display())
        };
        return Ok(VerbOutput::new(stdout, String::new()));
    }

    let verify_dir = project_dir.join(".verify");
    std::fs::create_dir_all(&verify_dir).map_err(|err| io_failure(&verify_dir, &err))?;
    let scratch = verify_dir.join(format!(".{slug}.{}.tmp", std::process::id()));
    let log = File::create(&scratch).map_err(|err| io_failure(&scratch, &err))?;
    let started = Instant::now();
    let ran = run_command(&command_line, &dir, log, timeout_secs(env));
    let seconds = started.elapsed().as_secs();
    let log_bytes = std::fs::read(&scratch).map_err(|err| io_failure(&scratch, &err));
    let _ = std::fs::remove_file(&scratch);
    let (mut rc, log_bytes) = (ran?, log_bytes?);
    let digest: String = sha256_hex_32(&log_bytes).chars().take(12).collect();

    let mut stderr = String::new();
    let mut offending: Vec<String> = Vec::new();
    // A pass that also rewrote what it was not allowed to touch is not a pass.
    if rc == 0 && !touch.is_empty() {
        if git_output(&dir, &["rev-parse", "--git-dir"]).is_none() {
            return Err(MedhaError::Usage(format!(
                "{slug} declares touch:: but {} is not a git repository",
                dir.display()
            )));
        }
        let globs: Vec<&str> = touch.split(',').filter(|glob| !glob.is_empty()).collect();
        offending = changed_files(&dir)
            .into_iter()
            .filter(|path| {
                !globs
                    .iter()
                    .any(|glob| glob_matches(glob.as_bytes(), path.as_bytes()))
            })
            .collect();
        if !offending.is_empty() {
            rc = 1;
            stderr.push_str(&format!(
                "{slug} changed files outside touch::{touch}: {}\n",
                offending.join(" ")
            ));
        }
    }
    let outcome = if rc == 0 { "passed" } else { "failed" };
    let (sha_token, diff) = judged(&dir);
    if diff.is_none() {
        stderr.push_str(&format!(
            "note: {} has no git commit; stamping sha:none\n",
            dir.display()
        ));
    }
    // The score is computed from the receipt being written, not from the one it
    // replaces: a second verification must never inherit the first one's number.
    let scored = match &diff {
        Some(diff) => format!("outcome {outcome} · {sha_token} · {diff}"),
        None => format!("outcome {outcome} · {sha_token}"),
    };
    let confidence = crate::score::of(&dir, &scored, task).value;
    let receipt = receipt_of(&sha_token, diff.as_deref(), confidence, &offending);

    let options = LockOptions::from_env(env, cli.wait.as_deref())?;
    let _guard = lock::acquire_with(project_dir, &options, env)?;
    let log_path = verify_dir.join(format!("{slug}.log"));
    write_atomic(&log_path, &log_bytes)?;
    let before = read_snapshot(file)?;
    let mut doc = Document::from_bytes(&before)?;
    let run_value = doc
        .require_task(slug)?
        .block(&BlockKind::Run)
        .map(|block| without_receipt(&block.value));
    match run_value {
        Some(run) => {
            let updated = format!("{run} · outcome {outcome}{receipt}");
            doc.upsert_block(slug, BlockKind::Run, &updated)?;
        }
        None => {
            let line = format!("verified {} · outcome {outcome}{receipt}", stamp(clock));
            doc.append_block(slug, BlockKind::Run, &line)?;
        }
    }
    commit(file, doc.render_bytes(), Some(&before))?;

    if !log_bytes.is_empty() {
        let text = String::from_utf8_lossy(&log_bytes);
        let lines: Vec<&str> = text.lines().collect();
        stderr.push_str("--- last lines of the acceptance command ---\n");
        for line in &lines[lines.len().saturating_sub(15)..] {
            stderr.push_str(line);
            stderr.push('\n');
        }
    }
    let stdout = if cli.json {
        json_pretty(&json!({
            "boundary_violations": offending,
            "confidence": confidence,
            "diff": diff,
            "dry_run": false,
            "exit_code": rc,
            "log_path": format!(".verify/{slug}.log"),
            "log_sha256": digest,
            "outcome": outcome,
            "path": file.display().to_string(),
            "project": project_name(&doc, project_dir),
            "seconds": seconds,
            "sha": sha_token,
            "slug": slug,
        }))
    } else {
        format!(
            "{slug}: {outcome} in {seconds}s (rc={rc}, log .verify/{slug}.log, sha {digest})\n{slug}: judged {sha_token}{}\n",
            diff.as_ref().map_or(String::new(), |d| format!(" {d}"))
        )
    };
    Ok(VerbOutput {
        stdout,
        stderr,
        exit_code: if rc == 0 { 0 } else { 5 },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs_stay_in_a_segment_unless_doubled() {
        let cases = [
            ("src/**", "src/app.py", true),
            ("src/**", "src/a/b.py", true),
            ("src/**", "README.md", false),
            ("src/*", "src/a/b.py", false),
            ("docs/*.md", "docs/a.md", true),
            ("docs/*.md", "docs/a/b.md", false),
            ("**/x.py", "a/b/x.py", true),
            ("a?c", "abc", true),
            ("a?c", "a/c", false),
            ("exact.txt", "exact.txt", true),
            ("exact.txt", "exact.txtx", false),
        ];
        for (glob, path, want) in cases {
            assert_eq!(
                glob_matches(glob.as_bytes(), path.as_bytes()),
                want,
                "{glob} {path}"
            );
        }
    }

    #[test]
    fn the_diffstat_becomes_a_token() {
        assert_eq!(
            diff_token(" 2 files changed, 3 insertions(+), 1 deletion(-)"),
            "diff:+3/-1,2f"
        );
        assert_eq!(
            diff_token(" 1 file changed, 1 deletion(-)"),
            "diff:+0/-1,1f"
        );
        assert_eq!(diff_token(""), "diff:+0/-0,0f");
    }

    #[test]
    fn an_earlier_receipt_is_dropped() {
        let run = "started 2026-12-07 09:00 · outcome failed · sha:abc1234 · diff:+1/-0,1f+dirty · confidence 40 · boundary: README.md · repo acme";
        assert_eq!(without_receipt(run), "started 2026-12-07 09:00 · repo acme");
    }
}
