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
use crate::ledger::{BlockKind, Document, TaskBlock};

pub mod acceptance;
pub mod add;
pub mod archive;
pub mod audit;
pub mod block;
pub mod cleanup;
pub mod daily;
pub mod done;
pub mod exec;
pub mod harness;
pub mod index;
pub mod init;
pub mod lint;
pub mod list;
pub mod log;
pub mod r#loop;
pub mod migrate;
pub mod nightly;
pub mod note;
pub mod pr;
pub mod preflight;
pub mod queue;
pub mod ready;
pub mod review;
pub mod round;
pub mod score;
pub mod start;
pub mod status;
pub mod trace;
pub mod track;
pub mod verify;

/// How often a child process is looked at while waiting for it.
pub(crate) const POLL: Duration = Duration::from_millis(20);

/// `line` run through the shell as written: `bash -c`, or `cmd /C` on Windows.
#[must_use]
pub(crate) fn shell(line: &str) -> Command {
    let (program, flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("bash", "-c")
    };
    let mut command = Command::new(program);
    command.arg(flag).arg(line);
    command
}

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

/// A readable slug of at most 48 characters, cut at a word.
#[must_use]
pub fn slugify(title: &str) -> String {
    let mut slug = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    if slug.len() <= 48 {
        return slug.to_owned();
    }
    let head = &slug[..48];
    let cut = head.rsplit_once('-').map_or(head, |(words, _)| words);
    match cut.trim_matches('-') {
        "" => head.trim_matches('-').to_owned(),
        cut => cut.to_owned(),
    }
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

/// The first line of `text` whose value for `key` is non-empty: the `key` at the start, or
/// after a list dash. The value is trimmed but may keep trailing markers.
#[must_use]
pub(crate) fn field_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim_start();
        let line = match line.strip_prefix('-') {
            Some(rest) if rest.starts_with([' ', '\t']) => rest.trim_start(),
            _ => line,
        };
        line.strip_prefix(key).map(|value| value.trim().to_owned())
    })
}

/// The command of the first `kpi::` line of a `loop.md` body: everything up to the next
/// `direction::`, `blind::` or `value::` marker, with one pair of backticks removed.
#[must_use]
pub(crate) fn kpi_command(text: &str) -> Option<String> {
    let raw = field_value(text, "kpi::")?;
    let cut = ["direction::", "blind::", "value::"]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandAuthor {
    Me,
    Agent,
    Other(String),
}

#[must_use]
pub fn command_author(verify_md: &str) -> Option<CommandAuthor> {
    for line in verify_md.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("written-by")
            && let Some(value) = rest.trim_start().strip_prefix(':')
        {
            return Some(match value.trim() {
                "me" => CommandAuthor::Me,
                "agent" => CommandAuthor::Agent,
                other => CommandAuthor::Other(other.to_owned()),
            });
        }
    }
    None
}

#[must_use]
pub fn command_trusted(verify_md: &str) -> bool {
    verify_md.lines().any(|line| {
        let trimmed = line.trim_start();
        !trimmed.starts_with('#')
            && trimmed
                .strip_prefix("trusted")
                .and_then(|rest| rest.trim_start().strip_prefix(':'))
                .is_some_and(|value| value.trim() == "true")
    })
}

pub fn command_trust(verify_md: &str) -> Result<(), String> {
    match command_author(verify_md) {
        Some(CommandAuthor::Me) => Ok(()),
        Some(CommandAuthor::Agent) if command_trusted(verify_md) => Ok(()),
        Some(CommandAuthor::Agent) => Err("its command says 'written-by: agent'".to_owned()),
        Some(CommandAuthor::Other(value)) => {
            Err(format!("its 'written-by: {value}' is not 'me' or 'agent'"))
        }
        None => Err("it has no 'written-by:' line".to_owned()),
    }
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

/// Append one line to the round log of a project that has one. A project that never
/// started a round has no `.medha/loop-log.md` and nothing is written.
///
/// Returns a warning when the line could not be appended.
#[must_use]
pub fn loop_record(project_dir: &Path, line: &str) -> Option<String> {
    use std::io::Write;
    let log = crate::paths::state_file(project_dir, "loop-log.md");
    if !log.is_file() {
        return None;
    }
    let written = std::fs::OpenOptions::new()
        .append(true)
        .open(&log)
        .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()));
    written.err().map(|_| {
        format!(
            "medha: warning: not recorded in {}: {line}\n",
            log.display()
        )
    })
}

/// One line for the loop round that counts gate stops.
#[must_use]
pub fn record_gate_refusal(project_dir: &Path, code: i32, slug: &str, now: &str) -> Option<String> {
    loop_record(
        project_dir,
        &format!("**Gate:** exit {code} · {slug} · {now}"),
    )
}

// --- projects of a vault ---------------------------------------------------

/// The canonical vault root, the yardstick of every containment check.
fn canonical_vault(vault: &Path) -> Result<PathBuf, MedhaError> {
    std::fs::canonicalize(vault)
        .map_err(|_| MedhaError::Usage(format!("vault not found: {}", vault.display())))
}

/// `file` resolved, refused when it lands outside `base`: a symlink under the
/// vault is not the vault (`tests/hardening-test.sh`).
fn contained(base: &Path, file: &Path) -> Result<PathBuf, MedhaError> {
    let canonical = std::fs::canonicalize(file).map_err(|err| io_failure(file, &err))?;
    if canonical.starts_with(base) {
        Ok(canonical)
    } else {
        Err(MedhaError::Usage(format!(
            "{} resolves outside the vault {}",
            file.display(),
            base.display()
        )))
    }
}

/// `(folder name, project.md)` for every `<vault>/medha/*/project.md`, sorted by
/// folder name. Hidden folders are not projects.
///
/// # Errors
/// [`MedhaError::Usage`] when an entry resolves outside the vault.
pub fn project_entries(vault: &Path) -> Result<Vec<(String, PathBuf)>, MedhaError> {
    let folder = vault.join("medha");
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    let base = canonical_vault(vault)?;
    let listing = std::fs::read_dir(&folder).map_err(|err| io_failure(&folder, &err))?;
    let mut entries = Vec::new();
    for entry in listing {
        let entry = entry.map_err(|err| io_failure(&folder, &err))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let file = entry.path().join("project.md");
        if !file.is_file() {
            continue;
        }
        contained(&base, &file)?;
        entries.push((name, file));
    }
    entries.sort();
    Ok(entries)
}

/// The project's slug: `project:` in the frontmatter, else the folder name.
#[must_use]
pub fn slug_in_vault(doc: &Document, folder: &str) -> String {
    frontmatter_value(doc, "project")
        .filter(|value| !value.is_empty())
        .map_or_else(|| folder.to_owned(), str::to_owned)
}

/// The `project.md` of `project`: the folder of that name, else the project whose
/// frontmatter `project:` says so.
///
/// # Errors
/// [`MedhaError::Usage`] for an unknown project or one that resolves outside the vault.
pub fn find_project_in_vault(vault: &Path, project: &str) -> Result<PathBuf, MedhaError> {
    if is_kebab_slug(project) {
        let direct = vault.join("medha").join(project).join("project.md");
        if direct.is_file() {
            contained(&canonical_vault(vault)?, &direct)?;
            return Ok(direct);
        }
    }
    let mut available = Vec::new();
    for (folder, file) in project_entries(vault)? {
        let doc = Document::read_file(&file)?;
        let slug = slug_in_vault(&doc, &folder);
        if slug == project || folder == project {
            return Ok(file);
        }
        available.push(slug);
    }
    available.sort();
    available.dedup();
    let listed = if available.is_empty() {
        "none".to_owned()
    } else {
        available.join(", ")
    };
    Err(MedhaError::Usage(format!(
        "project '{project}' not found in {} (available: {listed})",
        vault.join("medha").display()
    )))
}

/// `owner/name` as the last two segments of a `repo:` value, lowercase, no `.git`.
fn repo_key(value: &str) -> String {
    let lowered = value.trim().to_lowercase();
    let trimmed = lowered.trim_end_matches('/');
    trimmed.strip_suffix(".git").unwrap_or(trimmed).to_owned()
}

fn last_two(key: &str) -> String {
    let parts: Vec<&str> = key.split('/').collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

/// The project whose frontmatter `repo:` is `repo`: equal, or one is the other's
/// last two segments (a board written before the slug rule may carry a path).
///
/// # Errors
/// [`MedhaError::Usage`] on a symlink escape, plus the codec errors.
pub fn project_for_repo(vault: &Path, repo: &str) -> Result<Option<(String, PathBuf)>, MedhaError> {
    let want = repo_key(repo);
    for (folder, file) in project_entries(vault)? {
        let doc = Document::read_file(&file)?;
        let declared = repo_key(frontmatter_value(&doc, "repo").unwrap_or(""));
        if declared.is_empty() {
            continue;
        }
        let tail = |key: &str| format!("/{}", last_two(key));
        if declared == want || want.ends_with(&tail(&declared)) || declared.ends_with(&tail(&want))
        {
            return Ok(Some((slug_in_vault(&doc, &folder), file)));
        }
    }
    Ok(None)
}

// --- task fields -----------------------------------------------------------

/// An inline `key::value` of a task, `""` when absent.
#[must_use]
pub fn field_of<'a>(task: &'a TaskBlock, key: &str) -> &'a str {
    task.field(key).map_or("", |f| f.value.as_str())
}

/// The value of a task's `**Name:**` block, `""` when absent.
#[must_use]
pub fn block_of<'a>(task: &'a TaskBlock, kind: &BlockKind) -> &'a str {
    task.block(kind).map_or("", |b| b.value.as_str())
}

/// Position of `priority` in `high, medium, low`; anything else is last.
#[must_use]
pub fn priority_rank(priority: &str) -> u8 {
    match priority {
        "high" => 0,
        "medium" => 1,
        "low" => 2,
        _ => 9,
    }
}

const OUTCOMES: [&str; 4] = ["passed", "failed", "budget-stop", "aborted"];

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The first `outcome <word>` in `text`: `\boutcome\s+(passed|failed|budget-stop|aborted)\b`.
#[must_use]
pub fn outcome_in(text: &str) -> Option<&'static str> {
    let bytes = text.as_bytes();
    for (at, _) in text.match_indices("outcome") {
        if at > 0 && is_word_byte(bytes[at - 1]) {
            continue;
        }
        let rest = &text[at + "outcome".len()..];
        let word = rest.trim_start_matches(char::is_whitespace);
        if word.len() == rest.len() {
            continue;
        }
        for name in OUTCOMES {
            if let Some(after) = word.strip_prefix(name)
                && !after.bytes().next().is_some_and(is_word_byte)
            {
                return Some(name);
            }
        }
    }
    None
}

/// What the verification runner stamped: the outcome of the task's **Run:**, else of its **Note:**.
#[must_use]
pub fn outcome_of(task: &TaskBlock) -> Option<&'static str> {
    [BlockKind::Run, BlockKind::Note]
        .iter()
        .filter_map(|kind| task.last_block(kind))
        .find_map(|block| outcome_in(&block.value))
}

/// A dependency is met when the blocker is done, or in review with a passing receipt.
#[must_use]
pub fn blocker_satisfied(task: &TaskBlock) -> bool {
    match task.status() {
        Some("done") => true,
        Some("review") => outcome_of(task) == Some("passed"),
        _ => false,
    }
}

/// `blocked_by::` as `(task slugs, external names)`; `external:` is stripped.
#[must_use]
pub fn split_blockers(task: &TaskBlock) -> (Vec<String>, Vec<String>) {
    let (mut slugs, mut external) = (Vec::new(), Vec::new());
    for entry in field_of(task, "blocked_by")
        .split(',')
        .filter(|entry| !entry.is_empty())
    {
        match entry.strip_prefix("external:") {
            Some(name) if !name.trim().is_empty() => external.push(name.trim().to_owned()),
            Some(_) => {}
            None => slugs.push(entry.to_owned()),
        }
    }
    (slugs, external)
}

/// What a task is still waiting on: each `blocked_by::` task that is missing or not settled,
/// then each `external:` name.
#[must_use]
pub fn waiting_on(doc: &Document, task: &TaskBlock) -> Vec<String> {
    let (needs, outside) = split_blockers(task);
    needs
        .into_iter()
        .filter(|slug| {
            !doc.tasks()
                .iter()
                .any(|other| other.slug() == Some(slug) && blocker_satisfied(other))
        })
        .chain(outside.into_iter().map(|name| format!("external:{name}")))
        .collect()
}

/// The task line as it is written in the note.
#[must_use]
pub fn header_of<'a>(doc: &'a Document, task: &TaskBlock) -> &'a str {
    doc.line_index()
        .lines
        .get(task.header_line)
        .map_or("", |line| line.content.slice(doc.render()))
}

/// The attempt the next run would be: one more than the `· back:` and **Rejected:** already there.
#[must_use]
pub fn next_attempt(doc: &Document, task: &TaskBlock) -> u64 {
    let backs: usize = task
        .blocks_of(&BlockKind::Run)
        .map(|block| {
            block
                .value_span
                .slice(doc.render())
                .matches("\u{b7} back:")
                .count()
        })
        .sum();
    (backs + task.blocks_of(&BlockKind::Rejected).count()) as u64 + 1
}

/// The git repository a note's `repo:` names on this machine: a path, or a URL or owner/name
/// whose last segment is found under `$MEDHA_REPOS` (default `~/projects`).
#[must_use]
pub fn resolve_repo_dir(
    note: &Path,
    raw: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if raw.is_empty() {
        return None;
    }
    let home = env("HOME").map(PathBuf::from).unwrap_or_default();
    let dir = if raw.starts_with('/') {
        PathBuf::from(raw)
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else {
        let beside = dir_of(note).join(raw);
        if beside.is_dir() {
            beside
        } else {
            let name = raw.strip_suffix('/').unwrap_or(raw);
            let name = name.strip_suffix(".git").unwrap_or(name);
            let name = name.rsplit('/').next().unwrap_or(name);
            let name = name.rsplit(':').next().unwrap_or(name);
            if name.is_empty() {
                return None;
            }
            let repos = env("MEDHA_REPOS")
                .filter(|value| !value.is_empty())
                .map_or_else(|| home.join("projects"), PathBuf::from);
            repos.join(name)
        }
    };
    git_output(&dir, &["rev-parse", "--git-dir"]).map(|_| dir)
}

/// One line of text: whitespace runs, newlines included, become one space.
#[must_use]
pub fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The table `list` and `ready` print: `nothing` or `{status:<11} {slug:<w}  {title}`.
#[must_use]
pub fn task_table(rows: &[(&str, &str, &str)]) -> String {
    if rows.is_empty() {
        return "nothing\n".to_owned();
    }
    let width = rows
        .iter()
        .map(|(_, slug, _)| slug.chars().count())
        .max()
        .unwrap_or(0);
    rows.iter()
        .map(|(status, slug, title)| format!("{status:<11} {slug:<width$}  {title}\n"))
        .collect()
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
    // Drained while it runs: a child that fills the pipe never exits.
    let reader = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut stdout = String::new();
            let _ = pipe.read_to_string(&mut stdout);
            stdout
        })
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ran::Exited {
                    code: status.code().unwrap_or(1),
                    stdout: reader
                        .and_then(|reader| reader.join().ok())
                        .unwrap_or_default(),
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
pub(crate) fn kill_tree(child: &mut std::process::Child) {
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
    fn the_author_line_decides_whether_the_command_runs() {
        assert_eq!(
            command_author("written-by: me\ncommand: true\n"),
            Some(CommandAuthor::Me)
        );
        assert_eq!(
            command_author("written-by : agent\ncommand: true\n"),
            Some(CommandAuthor::Agent)
        );
        assert_eq!(
            command_author("# written-by: me\ncommand: true\n"),
            None,
            "a commented line is not a declaration"
        );
        assert_eq!(
            command_author("written-by: nobody\n"),
            Some(CommandAuthor::Other("nobody".to_owned()))
        );
        assert!(command_trust("written-by: me\n").is_ok());
        assert!(command_trust("written-by: agent\ntrusted: true\n").is_ok());
        assert!(
            command_trust("written-by: agent\n")
                .err()
                .unwrap_or_default()
                .contains("written-by: agent")
        );
        assert!(
            command_trust("command: true\n")
                .err()
                .unwrap_or_default()
                .contains("no 'written-by:'")
        );
        assert!(command_trust("written-by: nobody\n").is_err());
        assert!(!command_trusted("# trusted: true\n"));
    }

    #[test]
    fn slugs_are_readable_and_cut_at_a_word() {
        assert_eq!(
            slugify("  Fix: the Login/Logout bug!! "),
            "fix-the-login-logout-bug"
        );
        assert_eq!(slugify("***"), "");
        let long = "alpha ".repeat(12);
        assert_eq!(slugify(&long), "alpha-".repeat(7) + "alpha");
        assert_eq!(slugify(&"x".repeat(60)), "x".repeat(48));
    }

    #[test]
    fn one_line_collapses() {
        assert_eq!(one_line("  a\nb\r\tc ", false), "a b \tc");
        assert_eq!(one_line("  a\nb\r\tc ", true), "a b  c");
    }
}
