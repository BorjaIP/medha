//! The first slice of ledger verbs: `start`, `done`, `trace`, `log`, `status`
//! and `index`, and the helpers they share.
//!
//! Every mutating verb follows one pipeline: validate the arguments, take the
//! vault lock, read the raw bytes, parse, apply byte splices through
//! [`crate::ledger::Document`], and land the result with
//! [`crate::atomic::write_atomic_with_options`], refusing the rename when the
//! file changed underneath (`ExpectedTarget::ExactBytes`).

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::atomic::{WriteOptions, write_atomic_with_options};
use crate::clock::{self, Clock};
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;

pub mod done;
pub mod index;
pub mod log;
pub mod start;
pub mod status;
pub mod trace;

/// How often a child process is looked at while waiting for it.
const POLL: Duration = Duration::from_millis(20);

/// What a verb hands back to `main`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerbOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: u8,
}

impl VerbOutput {
    #[must_use]
    pub fn new(stdout: String, stderr: String) -> Self {
        Self {
            stdout,
            stderr,
            exit_code: 0,
        }
    }
}

/// `^[a-z0-9]+(-[a-z0-9]+)*$`
#[must_use]
pub fn is_kebab_slug(text: &str) -> bool {
    !text.is_empty()
        && text.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// Pretty JSON with sorted keys and a final newline.
#[must_use]
pub fn json_pretty<T: Serialize>(value: &T) -> String {
    let rendered = serde_json::to_value(value)
        .and_then(|value| serde_json::to_string_pretty(&value))
        .unwrap_or_else(|err| format!("serialisation failed: {err}"));
    format!("{rendered}\n")
}

/// `YYYY-MM-DD HH:MM` for the injected clock.
#[must_use]
pub fn stamp(clock: &dyn Clock) -> String {
    clock.now().format(clock::FORMAT).to_string()
}

/// One trimmed line: newlines and carriage returns (and tabs when asked) become spaces.
#[must_use]
pub fn one_line(text: &str, tabs_too: bool) -> String {
    text.chars()
        .map(|c| {
            if c == '\n' || c == '\r' || (tabs_too && c == '\t') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// A read or write failure on `path`, as the generic failure (exit 1).
#[must_use]
pub fn io_failure(path: &Path, err: &std::io::Error) -> MedhaError {
    MedhaError::Failure(format!("{}: {err}", path.display()))
}

/// Read a file whose bytes will be the optimistic-concurrency snapshot.
///
/// # Errors
/// [`MedhaError::Failure`] when it cannot be read.
pub fn read_snapshot(path: &Path) -> Result<Vec<u8>, MedhaError> {
    std::fs::read(path).map_err(|err| io_failure(path, &err))
}

/// Land `after` at `path`: refused if the file is no longer `before`, or, for a
/// file that did not exist (`before` is `None`), if somebody created it meanwhile.
///
/// # Errors
/// The atomic writer's failure, as a [`MedhaError`].
pub fn commit(path: &Path, after: &[u8], before: Option<&[u8]>) -> Result<(), MedhaError> {
    let options = match before {
        Some(bytes) => WriteOptions::expect_bytes(bytes),
        None => WriteOptions::must_not_exist(),
    };
    write_atomic_with_options(path, after, &options)?;
    Ok(())
}

/// A task named on the command line, and the file that holds it.
#[derive(Debug, Clone)]
pub struct Target {
    pub file: PathBuf,
    pub project_dir: PathBuf,
    pub slug: String,
}

/// The directory that holds `file`, `.` for a bare file name.
#[must_use]
pub fn dir_of(file: &Path) -> PathBuf {
    match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// Resolve `<project.md> <slug>` or `<slug> --project <P>`.
///
/// The positional form never reads `config.md`.
///
/// # Errors
/// [`MedhaError::Usage`] for missing or extra arguments, a slug that is not
/// kebab-case, an unlisted vault or a missing file.
pub fn resolve_target(
    vault: Option<&Path>,
    project: Option<&str>,
    positional: [Option<&str>; 2],
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Target, MedhaError> {
    let [first, second] = positional;
    let (file, slug) = match project {
        Some(project) => {
            let (Some(slug), None) = (first, second) else {
                return Err(MedhaError::Usage(
                    "with --project, give only the slug: medha <verb> <slug> --project <project>"
                        .to_owned(),
                ));
            };
            let vault = config::resolve_vault(vault, env)?;
            (config::project_file(&vault, project)?, slug)
        }
        None => {
            let (Some(file), Some(slug)) = (first, second) else {
                return Err(MedhaError::Usage(
                    "usage: medha <verb> <project.md> <slug> (or <slug> --project <project>)"
                        .to_owned(),
                ));
            };
            (PathBuf::from(file), slug)
        }
    };
    if !is_kebab_slug(slug) {
        return Err(MedhaError::Usage(format!(
            "slug must be kebab-case: {slug}"
        )));
    }
    if !file.is_file() {
        return Err(MedhaError::Usage(format!(
            "no such file: {}",
            file.display()
        )));
    }
    Ok(Target {
        project_dir: dir_of(&file),
        file,
        slug: slug.to_owned(),
    })
}

/// A frontmatter scalar of a project note.
#[must_use]
pub fn frontmatter_value<'a>(doc: &'a Document, key: &str) -> Option<&'a str> {
    doc.frontmatter()
        .and_then(|fm| fm.get(key))
        .map(|field| field.value.as_str())
}

/// The project's slug: `project:` in the frontmatter, else the folder name.
#[must_use]
pub fn project_name(doc: &Document, project_dir: &Path) -> String {
    match frontmatter_value(doc, "project").filter(|value| !value.is_empty()) {
        Some(value) => value.to_owned(),
        None => folder_name(project_dir),
    }
}

/// The name of the (canonical) folder.
#[must_use]
pub fn folder_name(dir: &Path) -> String {
    let canonical = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    canonical
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The first `command:` line of a `verify.md` that is not a comment.
///
/// `None` when there is none or it is empty: the command is the whole line,
/// run through the shell as written.
#[must_use]
pub fn acceptance_command(verify_md: &str) -> Option<String> {
    for line in verify_md.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("command")
            && let Some(value) = rest.trim_start().strip_prefix(':')
        {
            let value = value.trim();
            return (!value.is_empty()).then(|| value.to_owned());
        }
    }
    None
}

/// Where the acceptance command runs: the `repo:` the project declares, else
/// the project folder.
#[must_use]
pub fn run_dir(project_dir: &Path, doc: &Document) -> PathBuf {
    let base = std::fs::canonicalize(project_dir).unwrap_or_else(|_| project_dir.to_path_buf());
    match frontmatter_value(doc, "repo").filter(|repo| !repo.is_empty()) {
        None => base,
        Some(repo) if Path::new(repo).is_absolute() => PathBuf::from(repo),
        Some(repo) => base.join(repo),
    }
}

/// One line for the loop round that counts gate stops. A project that never
/// started a round has no `.medha/loop-log.md` and nothing is written.
///
/// Returns a warning when the line could not be appended.
#[must_use]
pub fn record_gate_refusal(project_dir: &Path, code: i32, slug: &str, now: &str) -> Option<String> {
    use std::io::Write;
    let log = project_dir.join(".medha").join("loop-log.md");
    if !log.is_file() {
        return None;
    }
    let line = format!("**Gate:** exit {code} · {slug} · {now}\n");
    let written = std::fs::OpenOptions::new()
        .append(true)
        .open(&log)
        .and_then(|mut file| file.write_all(line.as_bytes()));
    written.err().map(|_| {
        format!(
            "medha: warning: not recorded in {}: {}\n",
            log.display(),
            line.trim_end()
        )
    })
}

/// How a supervised child ended.
#[derive(Debug)]
pub enum Ran {
    Exited { code: i32, stdout: String },
    TimedOut,
    SpawnFailed,
}

/// Run `command` with no stdin, no stderr and (unless `capture`) no stdout,
/// polling it every 20 ms and killing it, with the processes it started, when
/// `timeout` runs out.
#[must_use]
pub fn run_with_timeout(mut command: Command, timeout: Duration, capture: bool) -> Ran {
    command.stdin(Stdio::null()).stderr(Stdio::null());
    command.stdout(if capture {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let Ok(mut child) = command.spawn() else {
        return Ran::SpawnFailed;
    };
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = String::new();
                if let Some(mut pipe) = child.stdout.take() {
                    let _ = pipe.read_to_string(&mut stdout);
                }
                return Ran::Exited {
                    code: status.code().unwrap_or(1),
                    stdout,
                };
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            Ok(None) | Err(_) => {
                kill_tree(&mut child);
                return Ran::TimedOut;
            }
        }
    }
}

/// Kill the child and, on Unix, the process group it leads.
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-s", "KILL", "--", &format!("-{}", child.id())])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Run `git -C <repo> <args...>` and return its stdout, line ends trimmed, when it succeeds.
#[must_use]
pub fn git_output(repo: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim_end_matches(['\r', '\n'])
            .to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kebab_slugs() {
        for ok in ["a", "fix-login", "a1-b2", "0"] {
            assert!(is_kebab_slug(ok), "{ok}");
        }
        for bad in [
            "",
            "-",
            "A",
            "a_b",
            "a--b",
            "-a",
            "a-",
            "a b",
            "../x",
            "Not_A_Slug",
        ] {
            assert!(!is_kebab_slug(bad), "{bad}");
        }
    }

    #[test]
    fn acceptance_command_skips_comments() {
        let text = "# written by a person\n  # command: no\ncommand: cargo test  \n";
        assert_eq!(acceptance_command(text).as_deref(), Some("cargo test"));
        assert_eq!(acceptance_command("# command: nothing yet\n"), None);
        assert_eq!(acceptance_command("command:\ncommand: later\n"), None);
    }

    #[test]
    fn one_line_collapses() {
        assert_eq!(one_line("  a\nb\r\tc ", false), "a b \tc");
        assert_eq!(one_line("  a\nb\r\tc ", true), "a b  c");
    }
}
