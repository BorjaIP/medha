//! `medha lint`: validate project notes against `docs/protocol.md` (read-only).
//!
//! A line scanner, not the CST: a lint must report every problem of a malformed file, so it
//! walks the lines the way `scripts/medha-lint.sh` walks them with awk, and nothing is written.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::budget::budget_of_line;
use crate::cli::{Cli, LintArgs};
use crate::config;
use crate::error::MedhaError;
use crate::ledger::Document;
use crate::text_safety::has_bare_tag;
use crate::verbs::{
    VerbOutput, dir_of, frontmatter_value, git_output, is_kebab_slug, json_pretty, project_entries,
};

/// How a finding is printed, and whether it fails the file.
#[derive(Clone, Copy)]
enum Kind {
    /// `file:line: message`, fails.
    Error,
    /// `file:line: error: message`, fails.
    Labelled,
    /// `file:line: warning: message`, never fails.
    Warning,
    /// `file:line: warning: message`, but fails: what a skill without frontmatter gets.
    WarnedFailure,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Error => "",
            Kind::Labelled => "error: ",
            Kind::Warning | Kind::WarnedFailure => "warning: ",
        }
    }

    fn fails(self) -> bool {
        !matches!(self, Kind::Warning)
    }
}

type Finding = (usize, String, Kind);

struct Diag {
    file: String,
    finding: Finding,
}

const BINS: [&str; 25] = [
    "medha",
    "bash",
    "sh",
    "python",
    "python3",
    "node",
    "npm",
    "npx",
    "uv",
    "uvx",
    "gh",
    "git",
    "curl",
    "docker",
    "make",
    "pytest",
    "jq",
    "grep",
    "awk",
    "sed",
    "tar",
    "zip",
    "sha256sum",
    "ls",
    "cat",
];

const WS: [char; 2] = [' ', '\t'];

/// # Errors
/// [`MedhaError::Usage`] for no files, `--all` together with files, or an unlisted vault.
pub fn run(
    cli: &Cli,
    args: &LintArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    let files: Vec<PathBuf> = match (args.all, args.files.is_empty()) {
        (true, true) => {
            let vault = config::resolve_vault(cli.vault.as_deref(), env)?;
            project_entries(&vault)?
                .into_iter()
                .map(|(_, file)| file)
                .collect()
        }
        (false, false) => args.files.clone(),
        (true, false) => {
            return Err(MedhaError::Usage(
                "give files or --all, not both".to_owned(),
            ));
        }
        (false, true) => {
            return Err(MedhaError::Usage(
                "usage: medha lint <project.md> [<project.md> ...] | --all".to_owned(),
            ));
        }
    };

    let reports: Vec<(String, Vec<Diag>)> = files
        .iter()
        .map(|file| (file.display().to_string(), lint_file(file, env)))
        .collect();
    let ok = reports
        .iter()
        .flat_map(|(_, diags)| diags)
        .all(|diag| !diag.finding.2.fails());
    let stdout = if cli.json {
        let entries: Vec<Value> = reports
            .iter()
            .flat_map(|(path, diags)| file_entries(path, diags))
            .collect();
        json_pretty(&json!({"files": entries, "ok": ok}))
    } else {
        reports
            .iter()
            .flat_map(|(_, diags)| diags)
            .map(|diag| {
                let (line, message, kind) = &diag.finding;
                format!("{}:{line}: {}{message}\n", diag.file, kind.label())
            })
            .collect()
    };
    Ok(VerbOutput {
        stdout,
        stderr: String::new(),
        exit_code: u8::from(!ok),
    })
}

/// The entry of the linted file, then one for each other file its findings name.
fn file_entries(path: &str, diags: &[Diag]) -> Vec<Value> {
    let mut names = vec![path];
    for diag in diags {
        if !names.contains(&diag.file.as_str()) {
            names.push(&diag.file);
        }
    }
    names
        .into_iter()
        .map(|name| {
            let listed = |fails: bool| -> Vec<Value> {
                diags
                    .iter()
                    .filter(|d| d.file == name && d.finding.2.fails() == fails)
                    .map(|d| json!({"line": d.finding.0, "message": d.finding.1}))
                    .collect()
            };
            json!({"errors": listed(true), "path": name, "warnings": listed(false)})
        })
        .collect()
}

fn lint_file(path: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> Vec<Diag> {
    let shown = path.display().to_string();
    let own = |findings: Vec<Finding>| -> Vec<Diag> {
        findings
            .into_iter()
            .map(|finding| Diag {
                file: shown.clone(),
                finding,
            })
            .collect()
    };
    let Ok(bytes) = std::fs::read(path) else {
        return own(vec![(0, "cannot read file".to_owned(), Kind::Error)]);
    };
    let doc = match Document::from_bytes(&bytes) {
        Ok(doc) => doc,
        Err(err) => return own(vec![(0, err.to_string(), Kind::Error)]),
    };
    let raw = doc.render();
    let lines: Vec<&str> = doc
        .line_index()
        .lines
        .iter()
        .map(|line| line.content.slice(raw))
        .collect();
    if path.file_name().is_some_and(|name| name == "SKILL.md") {
        return own(lint_skill(&lines));
    }

    let mut diags = Vec::new();
    if doc.line_index().mixed_eol {
        let message = "mixed LF and CRLF line endings".to_owned();
        diags.extend(own(vec![(0, message, Kind::Warning)]));
    }
    let dir = dir_of(path);
    let project_md = dir.join("project.md");
    if project_md.is_file() && !dir.join("notes").is_dir() {
        diags.push(Diag {
            file: if dir == Path::new(".") {
                "project.md".to_owned()
            } else {
                project_md.display().to_string()
            },
            finding: (
                0,
                "project folder has no notes/ (one note per subject; see docs/protocol.md section 9)"
                    .to_owned(),
                Kind::Warning,
            ),
        });
    }
    let checkable = repo_here(path, frontmatter_value(&doc, "repo").unwrap_or(""), env);
    let wants_verify = checkable
        && path.file_name().is_some_and(|name| name == "project.md")
        && !dir.join("verify.md").is_file();

    diags.extend(own(scan_board(&lines, checkable, wants_verify)));
    diags.extend(own(dependencies(&lines)));
    let loop_md = dir.join("loop.md");
    if let Ok(text) = std::fs::read_to_string(&loop_md) {
        let file = loop_md.display().to_string();
        diags.extend(blind_spots(&text).into_iter().map(|(line, message)| Diag {
            file: file.clone(),
            finding: (line, message, Kind::Labelled),
        }));
    }
    diags
}

/// Whether the frontmatter `repo:` names a git repository on this machine: a path, or a URL
/// or owner/name whose last segment is found under `$MEDHA_REPOS` (default `~/projects`).
fn repo_here(note: &Path, raw: &str, env: &dyn Fn(&str) -> Option<OsString>) -> bool {
    if raw.is_empty() {
        return false;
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
                return false;
            }
            let repos = env("MEDHA_REPOS")
                .filter(|value| !value.is_empty())
                .map_or_else(|| home.join("projects"), PathBuf::from);
            repos.join(name)
        }
    };
    git_output(&dir, &["rev-parse", "--git-dir"]).is_some()
}

// --- text helpers -----------------------------------------------------------

/// The text between pairs of `quote`, leftmost first, empty pairs skipped.
fn spans(text: &str, quote: char) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find(quote) {
        let after = &rest[open + quote.len_utf8()..];
        match after.find(quote) {
            None => break,
            Some(0) => rest = after,
            Some(end) => {
                found.push(&after[..end]);
                rest = &after[end + quote.len_utf8()..];
            }
        }
    }
    found
}

/// What follows the leading blanks of an indented line; `None` for a line that is not indented.
fn indented(line: &str) -> Option<&str> {
    line.starts_with(WS).then(|| line.trim_start_matches(WS))
}

/// The value of `**<name>:**` on an indented line, leading spaces dropped.
fn block_value<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = indented(line)?
        .strip_prefix("**")?
        .strip_prefix(name)?
        .strip_prefix(":**")?;
    Some(rest.trim_start_matches(' '))
}

/// `- [ ] #task` and its checkbox; what follows it is left for the caller.
fn task_prefix(line: &str) -> Option<(bool, &str)> {
    let rest = line.strip_prefix("- [")?;
    let mark = rest
        .chars()
        .next()
        .filter(|c| matches!(c, ' ' | 'x' | 'X'))?;
    let rest = rest[1..].strip_prefix("] #task")?;
    Some((mark != ' ', rest))
}

fn one_of(value: &str, list: &[&str]) -> bool {
    list.contains(&value)
}

/// `outcome` followed by blanks and one of `words`.
fn has_outcome(line: &str, words: &[&str]) -> bool {
    line.match_indices("outcome").any(|(at, found)| {
        let rest = &line[at + found.len()..];
        let word = rest.trim_start_matches(WS);
        word.len() < rest.len() && words.iter().any(|w| word.starts_with(w))
    })
}

/// A **Trace:** line names something a person can check: a commit sha (7 to 40 hex digits),
/// an issue or PR number, an https:// URL or a log under `.verify/`.
fn verifiable(line: &str) -> bool {
    let bytes = line.as_bytes();
    let numbered = line
        .match_indices('#')
        .any(|(at, _)| bytes.get(at + 1).is_some_and(u8::is_ascii_digit));
    let url = line.match_indices("https://").any(|(at, found)| {
        line[at + found.len()..]
            .chars()
            .next()
            .is_some_and(|c| !WS.contains(&c))
    });
    let log = line.match_indices(".verify/").any(|(at, _)| {
        at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_')
    });
    numbered
        || url
        || log
        || line
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|token| {
                (7..=40).contains(&token.len())
                    && token
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
}

fn cites_session(line: &str) -> bool {
    line.match_indices("sessions/").any(|(at, found)| {
        let rest = &line[at + found.len()..];
        let name = rest.trim_start_matches(|c: char| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-')
        });
        name.len() < rest.len() && name.starts_with('/')
    })
}

/// A command in backticks decides an acceptance item; a noun phrase does not.
fn names_command(item: &str) -> bool {
    spans(item, '`').into_iter().any(|inner| {
        let first = inner
            .trim_start_matches(' ')
            .split(' ')
            .next()
            .unwrap_or("");
        let program = first.rsplit('/').next().unwrap_or(first);
        one_of(program, &BINS)
            || inner.contains('/')
            || [".sh", ".py", ".js", ".ts", ".json", ".md", ".toml", ".yaml"]
                .iter()
                .any(|ext| inner.ends_with(ext))
    })
}

/// Items `1. ` .. `30. ` of an acceptance line: item N ends where ` N+1. ` starts.
fn acceptance_items(text: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let mut rest = text;
    for k in 1..=30 {
        let marker = format!("{k}. ");
        let Some((at, _)) = rest
            .match_indices(&marker)
            .find(|(at, _)| *at == 0 || rest.as_bytes()[at - 1] == b' ')
        else {
            break;
        };
        let tail = &rest[at + marker.len()..];
        let next = format!(" {}. ", k + 1);
        items.push(tail.find(&next).map_or(tail, |end| &tail[..end]));
        rest = tail;
    }
    items
}

// --- SKILL.md ---------------------------------------------------------------

/// A skill is linted for the one thing a reader decides on: the description is the trigger.
fn lint_skill(lines: &[&str]) -> Vec<Finding> {
    if lines.first().is_some_and(|first| *first != "---") {
        let message = "missing frontmatter (a skill must start with ---)".to_owned();
        return vec![(1, message, Kind::WarnedFailure)];
    }
    let (mut closed, mut has_name, mut description) = (false, false, None::<(usize, String)>);
    for (index, line) in lines.iter().enumerate().skip(1) {
        if *line == "---" {
            closed = true;
            break;
        }
        if line.starts_with("name:") {
            has_name = true;
        } else if let Some(rest) = line.strip_prefix("description:") {
            let rest = rest.trim_start_matches(' ');
            let rest = rest.strip_prefix(['>', '|']).unwrap_or(rest);
            description = Some((index + 1, rest.trim_start_matches(' ').to_owned()));
        } else if let Some((_, text)) = description.as_mut()
            && line.starts_with(' ')
        {
            text.push(' ');
            text.push_str(line);
        }
    }
    if !closed {
        return vec![(
            1,
            "frontmatter is not closed".to_owned(),
            Kind::WarnedFailure,
        )];
    }
    let mut found = Vec::new();
    if !has_name {
        found.push((1, "frontmatter missing \"name\"".to_owned(), Kind::Warning));
    }
    let Some((line, text)) = description else {
        let message = "frontmatter missing \"description\"".to_owned();
        found.push((1, message, Kind::WarnedFailure));
        return found;
    };
    if !text.to_lowercase().contains("use when") && spans(&text, '"').is_empty() {
        found.push((
            line,
            "description has no trigger: say \"Use when the user says \\\"...\\\"\" so a reader knows when to load it"
                .to_owned(),
            Kind::Warning,
        ));
    }
    found
}

// --- project notes ----------------------------------------------------------

/// The task collected so far.
struct Task {
    line: usize,
    checked: bool,
    fields: HashMap<String, String>,
    description: Option<(usize, usize)>,
    in_description: bool,
    acceptance: Option<(usize, String)>,
    runs: usize,
    has_trace: bool,
    in_trace: bool,
    trace_ok: bool,
    has_baseline: bool,
    has_rejected: bool,
}

impl Task {
    fn field(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }
}

struct Scan {
    found: Vec<Finding>,
    seen: HashMap<String, usize>,
    reviews: usize,
    checkable: bool,
}

impl Scan {
    fn err(&mut self, line: usize, message: impl Into<String>) {
        self.found.push((line, message.into(), Kind::Error));
    }

    fn warn(&mut self, line: usize, message: impl Into<String>) {
        self.found.push((line, message.into(), Kind::Warning));
    }

    /// Required fields, allowed values, and the rules that tie a status to its blocks.
    fn finish(&mut self, task: Task) {
        let at = task.line;
        if let Some((line, len)) = task.description
            && len > 600
        {
            self.warn(line, format!("description is {len} chars (over 600); move the detail to the odd/ task document and keep a short summary"));
        }
        for (key, allowed) in [
            ("owner", &["me", "agent"][..]),
            ("priority", &["high", "medium", "low"]),
            ("type", &["feature", "fix", "research", "review", "chore"]),
        ] {
            match task.field(key) {
                None => self.err(at, format!("missing field \"{key}\"")),
                Some(value) if !one_of(value, allowed) => {
                    self.err(
                        at,
                        format!("invalid {key} \"{value}\" ({})", allowed.join("|")),
                    );
                }
                Some(_) => {}
            }
        }
        match task.field("slug") {
            None => self.err(at, "missing field \"slug\""),
            Some(slug) => {
                if !is_kebab_slug(slug) {
                    self.err(at, format!("slug \"{slug}\" is not kebab-case"));
                }
                if let Some(first) = self.seen.get(slug) {
                    let first = *first;
                    self.err(
                        at,
                        format!("duplicate slug \"{slug}\" (first used on line {first})"),
                    );
                } else {
                    self.seen.insert(slug.to_owned(), at);
                }
            }
        }
        let owner_me = task.field("owner") == Some("me");
        match task.field("status") {
            None => self.err(at, "missing field \"status\""),
            Some(status @ ("planning" | "approved")) => self.err(
                at,
                format!("retired state \"{status}\" (use backlog|in-progress|review|done|blocked)"),
            ),
            Some(status)
                if !one_of(
                    status,
                    &["backlog", "in-progress", "review", "done", "blocked"],
                ) =>
            {
                self.err(
                    at,
                    format!(
                        "invalid status \"{status}\" (backlog|in-progress|review|done|blocked)"
                    ),
                );
            }
            Some(status) => {
                if status == "done" && !task.checked {
                    self.err(at, "checkbox must be [x] when status is done");
                }
                if status != "done" && task.checked {
                    self.err(at, format!("checkbox must be [ ] when status is {status}"));
                }
                if status == "in-progress" && task.runs == 0 {
                    self.err(at, "status in-progress requires **Run:**");
                }
                if (status == "review" || status == "done") && !task.has_trace && !owner_me {
                    self.err(at, format!("status {status} requires **Trace:**"));
                }
                if status == "review" {
                    self.reviews += 1;
                    if !task.has_baseline {
                        self.err(at, "status review requires **Baseline:**");
                    }
                }
                if status == "done" && !task.has_baseline {
                    self.warn(at, "status done has no **Baseline:** (closed before the rule, or never started with medha-start.sh)");
                }
                if self.checkable
                    && status == "review"
                    && task.has_trace
                    && !task.trace_ok
                    && !owner_me
                {
                    self.warn(at, "status review has a **Trace:** with no verifiable identifier (a commit sha, #<number>, an https:// URL or a .verify/ path)");
                }
            }
        }
        let slug = task.field("slug").unwrap_or("");
        if task.field("status") == Some("review")
            && let Some((line, text)) = &task.acceptance
        {
            for (index, item) in acceptance_items(text).into_iter().enumerate() {
                if !names_command(item) {
                    self.warn(*line, format!("{slug} acceptance item {} names no command; write the one that decides it, in backticks", index + 1));
                }
            }
        }
        if task.runs > 1 && !task.has_rejected {
            self.warn(at, format!("{slug} has {} runs and no **Rejected:** line; the next attempt cannot know what was already refused", task.runs));
        }
    }
}

fn scan_board(lines: &[&str], checkable: bool, wants_verify: bool) -> Vec<Finding> {
    let mut scan = Scan {
        found: Vec::new(),
        seen: HashMap::new(),
        reviews: 0,
        checkable,
    };
    let (mut in_frontmatter, mut has_project, mut has_status, mut fence) =
        (false, false, false, false);
    let mut task: Option<Task> = None;
    for (index, line) in lines.iter().enumerate() {
        let number = index + 1;
        if number == 1 {
            if *line == "---" {
                in_frontmatter = true;
            } else {
                scan.err(1, "missing frontmatter (file must start with ---)");
            }
            continue;
        }
        if in_frontmatter {
            if *line == "---" {
                in_frontmatter = false;
                if !has_project {
                    scan.err(number, "frontmatter missing \"project\"");
                }
                if !has_status {
                    scan.err(number, "frontmatter missing \"status\"");
                }
            } else if let Some(rest) = line.strip_prefix("project:") {
                has_project |= !rest.trim_start_matches(' ').is_empty();
            } else if let Some(rest) = line.strip_prefix("status:") {
                has_status = true;
                let value = rest.trim_start_matches(' ');
                if !one_of(value, &["active", "paused", "done", "archived"]) {
                    scan.err(
                        number,
                        format!("invalid project status \"{value}\" (active|paused|done|archived)"),
                    );
                }
            }
            continue;
        }
        if line.starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        if has_bare_tag(line) {
            scan.err(number, "bare <tag> outside backticks (Obsidian reads it as an unclosed HTML tag and stops rendering below it); wrap it in backticks");
        }
        if let Some((checked, rest)) = task_prefix(line)
            && (rest.is_empty() || rest.starts_with(' '))
        {
            if let Some(done) = task.take() {
                scan.finish(done);
            }
            let fields = line
                .split(' ')
                .filter_map(|token| token.split_once("::"))
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect();
            if let Err(message) = budget_of_line(line) {
                scan.err(number, message);
            }
            task = Some(Task {
                line: number,
                checked,
                fields,
                description: None,
                in_description: false,
                acceptance: None,
                runs: 0,
                has_trace: false,
                in_trace: false,
                trace_ok: false,
                has_baseline: false,
                has_rejected: false,
            });
            continue;
        }
        let Some(current) = task.as_mut() else {
            continue;
        };
        if let Some(text) = block_value(line, "Description") {
            current.description = Some((number, text.chars().count()));
            current.in_description = true;
            current.in_trace = false;
        } else if let Some(text) = indented(line) {
            if text.starts_with("**") {
                current.in_description = false;
                current.in_trace = false;
            }
            if current.in_description && !text.is_empty() {
                if let Some((_, len)) = current.description.as_mut() {
                    *len += 1 + text.chars().count();
                }
            } else if let Some(text) = block_value(line, "Acceptance") {
                current.acceptance = Some((number, text.to_owned()));
            } else if block_value(line, "Rejected").is_some() {
                current.has_rejected = true;
            } else if block_value(line, "Baseline")
                .is_some_and(|text| !text.trim_start_matches(WS).is_empty())
            {
                current.has_baseline = true;
            } else if block_value(line, "Run").is_some() {
                current.runs += 1;
            } else if block_value(line, "Trace").is_some() {
                if cites_session(line) {
                    let slug = current.field("slug").unwrap_or("").to_owned();
                    scan.warn(number, format!("{slug} traces to a session transcript; that is quoted material, not evidence of an outcome"));
                }
                current.has_trace = true;
                current.in_trace = true;
                current.trace_ok |= verifiable(line);
            } else if current.in_trace && !text.is_empty() {
                current.trace_ok |= verifiable(line);
            }
        } else if !line.trim_matches(WS).is_empty()
            && let Some(done) = task.take()
        {
            scan.finish(done);
        }
    }
    if in_frontmatter {
        scan.err(lines.len(), "frontmatter is not closed");
    }
    if let Some(done) = task.take() {
        scan.finish(done);
    }
    if wants_verify && scan.reviews > 0 {
        let reviews = scan.reviews;
        scan.warn(0, format!("project has {reviews} task(s) in review and no verify.md beside project.md (the acceptance command a person writes; scripts/medha-verify.sh refuses to run without it)"));
    }
    scan.found
}

// --- dependencies -----------------------------------------------------------

/// A task line as the dependency pass sees it: no fence or frontmatter awareness.
struct Entry {
    line: usize,
    slug: String,
    deps: String,
    status: String,
    has_outcome: bool,
    failed: bool,
}

/// The first non-empty run of `accept` characters after `key` on the line.
fn value_after(line: &str, key: &str, accept: impl Fn(char) -> bool) -> String {
    line.match_indices(key)
        .map(|(at, found)| {
            line[at + found.len()..]
                .chars()
                .take_while(|c| accept(*c))
                .collect::<String>()
        })
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

/// A blocked_by naming nothing, or a cycle, makes "ready" a lie.
fn dependencies(lines: &[&str]) -> Vec<Finding> {
    let slug_char = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let mut entries: Vec<Entry> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if task_prefix(line).is_some() {
            entries.push(Entry {
                line: index + 1,
                slug: value_after(line, "slug::", slug_char),
                deps: value_after(line, "blocked_by::", |c| c != ' '),
                status: value_after(line, "status::", |c| c.is_ascii_lowercase() || c == '-'),
                has_outcome: false,
                failed: false,
            });
        } else if let Some(entry) = entries.last_mut()
            && block_value(line, "Run").is_some()
        {
            entry.has_outcome |= has_outcome(line, &["passed", "failed", "budget-stop", "aborted"]);
            entry.failed = has_outcome(line, &["failed"]);
        }
    }
    let known: HashSet<&str> = entries
        .iter()
        .map(|e| e.slug.as_str())
        .filter(|slug| !slug.is_empty())
        .collect();
    let awaited: HashSet<&str> = entries
        .iter()
        .filter(|e| !e.deps.is_empty())
        .flat_map(|e| e.deps.split(','))
        .collect();

    let mut found: Vec<Finding> = Vec::new();
    for entry in entries.iter().filter(|e| !e.deps.is_empty()) {
        for dep in entry.deps.split(',') {
            if dep == entry.slug {
                found.push((
                    entry.line,
                    format!("task {} is blocked_by itself", entry.slug),
                    Kind::Labelled,
                ));
            } else if !dep.starts_with("external:") && !known.contains(dep) {
                found.push((
                    entry.line,
                    format!(
                        "{} is blocked_by {dep}, which is not a task in this project",
                        entry.slug
                    ),
                    Kind::Labelled,
                ));
            }
        }
    }
    // A review is a claim that the work passes its own acceptance command: a failed receipt
    // under it is a contradiction, a missing one is only worth naming when something waits on it.
    let mut warned: Vec<Finding> = Vec::new();
    for entry in entries.iter().filter(|e| e.status == "review") {
        if !entry.has_outcome && awaited.contains(entry.slug.as_str()) {
            warned.push((entry.line, format!("{} is in review with no outcome, so nothing blocked by it can start (scripts/medha-verify.sh)", entry.slug), Kind::Warning));
        } else if entry.failed {
            found.push((entry.line, format!("{} is in review with a failed outcome; a review of known-broken work is a claim, not a verdict", entry.slug), Kind::Labelled));
        }
    }
    // Kahn: a task whose known blockers all resolved is resolved; what is left is a cycle.
    let mut resolved: HashSet<&str> = entries
        .iter()
        .filter(|e| e.deps.is_empty())
        .map(|e| e.slug.as_str())
        .collect();
    loop {
        let before = resolved.len();
        for entry in entries.iter().filter(|e| !e.slug.is_empty()) {
            if !resolved.contains(entry.slug.as_str())
                && entry
                    .deps
                    .split(',')
                    .all(|dep| !known.contains(dep) || resolved.contains(dep))
            {
                resolved.insert(&entry.slug);
            }
        }
        if resolved.len() == before {
            break;
        }
    }
    for entry in entries
        .iter()
        .filter(|e| !e.slug.is_empty() && !resolved.contains(e.slug.as_str()))
    {
        found.push((
            entry.line,
            format!("dependency cycle includes {}", entry.slug),
            Kind::Labelled,
        ));
    }
    found.extend(warned);
    found
}

// --- loop.md ----------------------------------------------------------------

/// `text` up to the first run of blanks that is followed by one of `keys`.
fn before_key<'a>(text: &'a str, keys: &[&str]) -> &'a str {
    let mut previous_blank = false;
    for (at, c) in text.char_indices() {
        let blank = WS.contains(&c);
        if blank && !previous_blank {
            let after = text[at..].trim_start_matches(WS);
            if keys.iter().any(|key| after.starts_with(key)) {
                return &text[..at];
            }
        }
        previous_blank = blank;
    }
    text
}

/// Fields as awk counts them when splitting on runs of blanks.
fn field_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut count = 1;
    let mut previous_blank = false;
    for c in text.chars() {
        let blank = WS.contains(&c);
        count += usize::from(blank && !previous_blank);
        previous_blank = blank;
    }
    count
}

/// A KPI is a lens, and every lens hides something: one with no blind spot, or a placeholder
/// of fewer than six words, is a metric whose cost is invisible.
fn blind_spots(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start_matches(WS);
        let after_dash = match trimmed.strip_prefix('-') {
            Some(rest) if rest.starts_with(WS) => rest.trim_start_matches(WS),
            Some(_) => continue,
            None => trimmed,
        };
        let Some(kpi) = after_dash.strip_prefix("kpi::") else {
            continue;
        };
        let kpi = kpi.trim_start_matches(WS);
        let command = before_key(kpi, &["direction::", "blind::", "value::"]);
        let number = index + 1;
        let blind_at = [" blind::", "\tblind::"]
            .iter()
            .filter_map(|marker| kpi.rfind(marker).map(|at| at + marker.len()))
            .max();
        let Some(blind_at) = blind_at else {
            found.push((number, format!("kpi {command} has no blind:: line; a KPI with no blind spot is a metric whose cost is invisible")));
            continue;
        };
        let blind = before_key(kpi[blind_at..].trim_start_matches(WS), &["value::"]);
        let words = field_count(blind);
        if words < 6 {
            found.push((number, format!("kpi {command} declares a blind:: of {words} words; a placeholder is not a blind spot")));
        }
    }
    found
}
